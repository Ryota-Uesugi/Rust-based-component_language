#![allow(dead_code)]
#![allow(clippy::collapsible_if)]

pub mod execute;
pub mod native_functions;
pub mod trace;

use crate::ast::*;
// 📌 [修正] execute.rsで定義した新しい環境コンテキスト構造体をインポート
use execute::EvalEnv;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};

pub use trace::TraceMode;

#[derive(Clone, Debug)]
pub enum Value {
    Int(i32),
    Float(f32),
    String(String),
    Bool(bool),
    Null,
    Instance(String, u64, Arc<RwLock<HashMap<String, Value>>>),
    Array(Arc<RwLock<Vec<Value>>>),
    Dict(Arc<RwLock<HashMap<String, Value>>>), // 📌 辞書型
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Null, Value::Null) => true,
            (Value::Instance(name1, id1, arc1), Value::Instance(name2, id2, arc2)) => {
                name1 == name2 && id1 == id2 && Arc::ptr_eq(arc1, arc2)
            }
            (Value::Array(a), Value::Array(b)) => Arc::ptr_eq(a, b),
            (Value::Dict(a), Value::Dict(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

pub enum ExecResult {
    Normal(Value),
    Return(Value),
    Throw(Value),
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub name: String,
    pub full_name: String,
    pub parent_name: Option<String>,
    pub children: Vec<String>,
    pub components: HashMap<String, Value>,
}

impl Entity {
    pub fn new(name: String, full_name: String, parent_name: Option<String>) -> Self {
        Entity {
            name,
            full_name,
            parent_name,
            children: Vec::new(),
            components: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskInfo {
    pub id: u64,
    pub description: String,
    pub cancel_flag: Arc<AtomicBool>,
}

#[derive(Clone)]
pub struct HotRuntime {
    pub blueprint: Arc<RwLock<SystemBlueprint>>,
    pub entities: Arc<RwLock<HashMap<String, Entity>>>,
    pub speed_ms: Arc<RwLock<u64>>,
    pub trace_sender: Sender<String>,
    pub(crate) instance_counter: Arc<AtomicU64>,
    pub(crate) trace_mode: Arc<AtomicU8>,
    pub active_tasks: Arc<RwLock<HashMap<u64, TaskInfo>>>,
    pub task_counter: Arc<AtomicU64>,
}

impl HotRuntime {
    pub fn new(blueprint: SystemBlueprint, trace_sender: Sender<String>) -> Self {
        HotRuntime {
            blueprint: Arc::new(RwLock::new(blueprint)),
            entities: Arc::new(RwLock::new(HashMap::new())),
            speed_ms: Arc::new(RwLock::new(0)),
            trace_sender,
            instance_counter: Arc::new(AtomicU64::new(1)),
            trace_mode: Arc::new(AtomicU8::new(TraceMode::Verbose as u8)),
            active_tasks: Arc::new(RwLock::new(HashMap::new())),
            task_counter: Arc::new(AtomicU64::new(1)),
        }
    }

    pub(crate) fn next_instance_id(&self) -> u64 {
        self.instance_counter.fetch_add(1, Ordering::SeqCst)
    }

    pub(crate) fn make_child_full_name(parent_full_name: &str, child_name: &str) -> String {
        format!("{}/{}", parent_full_name, child_name)
    }

    pub(crate) fn is_absolute_entity_name(name: &str) -> bool {
        name.contains('/')
    }

    pub(crate) fn local_entity_name(name: &str) -> String {
        name.rsplit('/').next().unwrap_or(name).to_string()
    }

    pub(crate) fn resolve_child_entity_name(
        &self,
        parent_entity_name: &str,
        child_name: &str,
    ) -> Result<String, String> {
        let ents = self.entities.read().unwrap();
        let parent = ents
            .get(parent_entity_name)
            .ok_or_else(|| format!("Entity '{}' not found", parent_entity_name))?;

        let candidate = if Self::is_absolute_entity_name(child_name) {
            child_name.to_string()
        } else {
            Self::make_child_full_name(&parent.full_name, child_name)
        };

        if parent.children.contains(&candidate) && ents.contains_key(&candidate) {
            Ok(candidate)
        } else {
            Err(format!(
                "Security Error: '{}' is not a child of '{}'",
                child_name, parent_entity_name
            ))
        }
    }

    pub fn create_entity(
        &self,
        entity_name: &str,
        parent_name: Option<String>,
    ) -> Result<(), String> {
        self.create_entity_inner(entity_name, parent_name)
            .map(|_| ())
    }

    pub(crate) fn create_entity_inner(
        &self,
        entity_name: &str,
        parent_name: Option<String>,
    ) -> Result<String, String> {
        let mut ents = self.entities.write().unwrap();
        let local_name = Self::local_entity_name(entity_name);

        let full_name = match parent_name.as_ref() {
            Some(p_name) => {
                let parent_entity = ents
                    .get(p_name)
                    .ok_or_else(|| format!("Parent entity '{}' not found", p_name))?;
                if Self::is_absolute_entity_name(entity_name) {
                    entity_name.to_string()
                } else {
                    Self::make_child_full_name(&parent_entity.full_name, entity_name)
                }
            }
            None => entity_name.to_string(),
        };

        if ents.contains_key(&full_name) {
            return Err(format!("Entity '{}' already exists", full_name));
        }

        if let Some(p_name) = parent_name.as_ref() {
            let parent_entity = ents
                .get_mut(p_name)
                .ok_or_else(|| format!("Parent entity '{}' not found", p_name))?;
            parent_entity.children.push(full_name.clone());
        }

        ents.insert(
            full_name.clone(),
            Entity::new(local_name, full_name.clone(), parent_name),
        );
        Ok(full_name)
    }

    /// 📌 [可読性向上] アーリーリターンを適用しネストを軽減
    pub(crate) fn validate_hierarchy_constraints(
        &self,
        entity_name: &str,
        class_name: &str,
    ) -> Result<(), String> {
        let bp = self.blueprint.read().unwrap();
        let ents = self.entities.read().unwrap();

        if !bp.classes.contains_key(class_name) {
            return Err(format!("Class '{}' NOT DEFINED", class_name));
        }

        let entity = ents
            .get(entity_name)
            .ok_or_else(|| format!("Entity '{}' not found", entity_name))?;

        let dep = match bp.dependencies.get(class_name) {
            Some(d) => d,
            None => return Ok(()),
        };

        for req_parent in &dep.require_parents {
            let p_name = entity.parent_name.as_ref().ok_or_else(|| {
                format!(
                    "Hierarchy Error: '{}' requires a parent with '{}', but it has no parent.",
                    class_name, req_parent
                )
            })?;

            let parent_entity = ents
                .get(p_name)
                .ok_or_else(|| format!("Parent '{}' not found", p_name))?;

            if !parent_entity.components.contains_key(req_parent) {
                return Err(format!(
                    "Hierarchy Error: '{}' requires parent to have '{}', but '{}' does not.",
                    class_name, req_parent, p_name
                ));
            }
        }

        for req_child in &dep.require_children {
            for child_name in &entity.children {
                if let Some(child_entity) = ents.get(child_name) {
                    if !child_entity.components.contains_key(req_child) {
                        return Err(format!(
                            "Hierarchy Error: '{}' requires all children to have '{}', but child '{}' does not.",
                            class_name, req_child, child_name
                        ));
                    }
                }
            }
        }

        Ok(())
    }

    pub fn attach_component(&self, entity_name: &str, class_name: &str) -> Result<bool, String> {
        let mut attaching = Vec::new();
        self.attach_component_inner(entity_name, class_name, &mut attaching)
    }

    pub(crate) fn attach_component_inner(
        &self,
        entity_name: &str,
        class_name: &str,
        attaching: &mut Vec<String>,
    ) -> Result<bool, String> {
        {
            let ents = self.entities.read().unwrap();
            let entity = ents
                .get(entity_name)
                .ok_or_else(|| format!("Entity '{}' not found", entity_name))?;
            if entity.components.contains_key(class_name) {
                return Ok(true);
            }
        }

        if attaching.contains(&class_name.to_string()) {
            return Ok(true);
        }

        attaching.push(class_name.to_string());

        let required_components = {
            let bp = self.blueprint.read().unwrap();
            bp.dependencies
                .get(class_name)
                .map(|d| d.requires.clone())
                .unwrap_or_default()
        };

        for req_class in required_components {
            self.attach_component_inner(entity_name, &req_class, attaching)?;
        }

        self.validate_hierarchy_constraints(entity_name, class_name)?;

        let instance = self.create_instance(class_name, false).map_err(|e| {
            if let Value::String(err_msg) = e {
                err_msg
            } else {
                format!("Failed to create instance of '{}'", class_name)
            }
        })?;

        {
            let mut ents = self.entities.write().unwrap();
            if let Some(entity) = ents.get_mut(entity_name) {
                if let Value::Instance(_, _, ctx) = &instance {
                    ctx.write().unwrap().insert(
                        "__entity".to_string(),
                        Value::String(entity_name.to_string()),
                    );
                }
                entity
                    .components
                    .insert(class_name.to_string(), instance.clone());
            }
        }

        attaching.retain(|x| x != class_name);

        if self.is_trace_basic_enabled() {
            self.add_trace(
                "ATTACH_COMPONENT",
                &format!("{}@{}", class_name, entity_name),
                &Self::value_label(&instance),
            );
        }

        Ok(true)
    }

    pub fn detach_component(&self, entity_name: &str, class_name: &str) -> bool {
        let mut ents = self.entities.write().unwrap();
        if let Some(entity) = ents.get_mut(entity_name) {
            if let Some(removed) = entity.components.remove(class_name) {
                if self.is_trace_basic_enabled() {
                    self.add_trace(
                        "DETACH_COMPONENT",
                        &format!("{}@{}", class_name, entity_name),
                        &Self::value_label(&removed),
                    );
                }
                return true;
            }
        }
        false
    }

    /// 📌 [修正] EvalEnvの適用と、ステップごとの処理分割による可読性向上
    pub(crate) fn transition_state(
        &self,
        task_id: Option<u64>,
        entity_name: &str,
        cls_name: &str,
        inst_ctx: &Arc<RwLock<HashMap<String, Value>>>,
        new_state_full: &str,
        check_public: bool,
    ) -> Result<(), Value> {
        let parts: Vec<&str> = new_state_full.split("::").collect();
        if parts.len() != 2 {
            return Err(Value::String("Invalid state reference".into()));
        }

        let state_name = parts[0];
        let item_name = parts[1];

        let current_state_full = inst_ctx.read().unwrap().get("__state").cloned();

        // 状態が変わらない場合は何もしない
        if let Some(Value::String(ref current)) = current_state_full {
            if current == new_state_full {
                return Ok(());
            }
        }

        // 遷移の許可状態を検証する
        if let Some(Value::String(ref current)) = current_state_full {
            let current_parts: Vec<&str> = current.split("::").collect();
            if current_parts.len() == 2 && current_parts[0] == state_name {
                let current_item_name = current_parts[1];
                let is_allowed = {
                    let bp = self.blueprint.read().unwrap();
                    let allowed = bp
                        .states
                        .get(state_name)
                        .and_then(|s| s.items.get(current_item_name))
                        .and_then(|i| i.allowed_transitions.as_ref());

                    if let Some(allowed_list) = allowed {
                        allowed_list.contains(&item_name.to_string())
                    } else {
                        true
                    }
                };

                if !is_allowed {
                    let err_msg = format!(
                        "StateTransitionError: Cannot transition from '{}' to '{}'",
                        current, new_state_full
                    );
                    if self.is_trace_basic_enabled() {
                        self.add_trace("ERROR", cls_name, &err_msg);
                    }
                    return Err(Value::String(err_msg));
                }
            }
        }

        // 次のステートの情報を取得
        let (assignments, on_enter_binding) = {
            let bp = self.blueprint.read().unwrap();
            let state_decl = bp
                .states
                .get(state_name)
                .ok_or_else(|| Value::String(format!("State '{}' not found", state_name)))?;
            let item_decl = state_decl
                .items
                .get(item_name)
                .ok_or_else(|| Value::String(format!("State item '{}' not found", item_name)))?;

            if check_public && item_decl.visibility != Visibility::Public {
                return Err(Value::String(format!(
                    "State '{}' is private and cannot be set from outside",
                    new_state_full
                )));
            }

            (
                item_decl.assignments.clone(),
                item_decl.bindings.get("onEnter").cloned(),
            )
        };

        if self.is_trace_basic_enabled() {
            self.add_trace("STATE_TRANSITION", cls_name, new_state_full);
        }

        inst_ctx.write().unwrap().insert(
            "__state".to_string(),
            Value::String(new_state_full.to_string()),
        );

        // 📌 実行コンテキスト (EvalEnv) の構築
        let env = EvalEnv {
            task_id,
            context: inst_ctx,
            entity_name,
        };

        // プロパティの初期代入 (Assignments) の実行
        let mut dummy_locals = HashMap::new();
        for (var_name, expr) in assignments {
            let is_const = {
                let bp = self.blueprint.read().unwrap();
                bp.classes
                    .get(cls_name)
                    .and_then(|cls| cls.fields.get(&var_name))
                    .map(|f| f.is_const)
                    .unwrap_or(false)
            };
            if is_const {
                return Err(Value::String(format!(
                    "Cannot reassign const field '{}' in state transition",
                    var_name
                )));
            }
            if let Ok(val) = self.eval_expr(env, &expr, &mut dummy_locals) {
                inst_ctx.write().unwrap().insert(var_name, val);
            }
        }

        // onEnterブロックの実行
        if let Some(binding) = on_enter_binding {
            let mut dummy_locals = HashMap::new();
            let _ = self.execute_statements(env, &binding.statements, &mut dummy_locals);
        }

        Ok(())
    }

    pub fn inspect_entity(&self, entity_name: &str) {
        let ents = self.entities.read().unwrap();
        if let Some(entity) = ents.get(entity_name) {
            println!("📦 Entity: {}", entity.full_name);
            println!("  ┣ LocalName: {}", entity.name);
            if let Some(ref p) = entity.parent_name {
                println!("  ┣ Parent: {}", p);
            }
            if !entity.children.is_empty() {
                println!("  ┣ Children:");
                for child_full_name in &entity.children {
                    if let Some(child) = ents.get(child_full_name) {
                        println!("  ┃  ┣ {} ({})", child.name, child.full_name);
                    } else {
                        println!("  ┃  ┣ {}", child_full_name);
                    }
                }
            }
            for (c_name, inst) in &entity.components {
                println!("  ┣ Component: {}", c_name);
                if let Value::Instance(class_name, instance_id, ctx) = inst {
                    println!(
                        "  ┃  ┣ InstanceId = {}",
                        Self::instance_label(class_name, *instance_id)
                    );
                    let ctx_read = ctx.read().unwrap();
                    if let Some(Value::String(st)) = ctx_read.get("__state") {
                        println!("  ┃  ┣ [State] = {}", st);
                    }
                    for (f_name, f_val) in ctx_read.iter() {
                        if f_name != "__class"
                            && f_name != "__id"
                            && f_name != "__entity"
                            && f_name != "__state"
                        {
                            println!("  ┃  ┣ {} = {}", f_name, Self::value_label(f_val));
                        }
                    }
                }
            }
        } else {
            println!("⚠️ エンティティ '{}' が存在しません。", entity_name);
        }
    }

    /// 📌 [修正] EvalEnvの適用
    pub(crate) fn create_instance(
        &self,
        cls_name: &str,
        _with_delay: bool,
    ) -> Result<Value, Value> {
        let bp = self.blueprint.read().unwrap();
        let cls = bp
            .classes
            .get(cls_name)
            .ok_or_else(|| Value::String("Class NOT DEFINED".into()))?;

        let instance_id = self.next_instance_id();
        let mut fields = HashMap::new();
        fields.insert("__class".into(), Value::String(cls_name.to_string()));
        fields.insert("__id".into(), Value::Int(instance_id as i32));
        let inst_ctx = Arc::new(RwLock::new(fields));

        // 初期化用の一時的なコンテキストを作成
        let env = EvalEnv {
            task_id: None,
            context: &inst_ctx,
            entity_name: "[Init]",
        };

        for (f_name, f_decl) in &cls.fields {
            let init_val = if let Some(ref expr) = f_decl.init_expr {
                let mut locals = HashMap::new();
                self.eval_expr(env, expr, &mut locals)
                    .unwrap_or(Value::Null)
            } else {
                match f_decl.type_decl {
                    TypeDecl::Int => Value::Int(0),
                    TypeDecl::Float => Value::Float(0.0),
                    TypeDecl::String => Value::String(String::new()),
                    TypeDecl::Bool => Value::Bool(false),
                    _ => Value::Null,
                }
            };
            inst_ctx.write().unwrap().insert(f_name.clone(), init_val);
        }

        let instance = Value::Instance(cls_name.to_string(), instance_id, Arc::clone(&inst_ctx));

        if self.is_trace_basic_enabled() {
            self.add_trace(
                "NEW",
                &Self::instance_label(cls_name, instance_id),
                &Self::value_label(&instance),
            );
        }

        let mut default_state = None;
        for (s_name, s_decl) in &bp.states {
            if s_name.starts_with(cls_name) || cls_name.starts_with(s_name) {
                for (item_name, item) in &s_decl.items {
                    if item.is_default {
                        default_state = Some(format!("{}::{}", s_name, item_name));
                        break;
                    }
                }
            }
        }

        drop(bp);

        if let Some(ds) = default_state {
            let _ = self.transition_state(None, "[Init]", cls_name, &inst_ctx, &ds, false);
        }

        Ok(instance)
    }
}
