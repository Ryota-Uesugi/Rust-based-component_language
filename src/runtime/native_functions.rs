use super::{HotRuntime, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const NATIVE_FUNCTIONS: &[&str] = &[
    "getComponent(className)",
    "getParent(className)",
    "getChild(childName, className)",
    "createEntity(entityName)",
    "child.attachComponent(childName, className)",
    "global.log(message) - コンソールにログを出力します",
    "global.random(min, max) - 指定範囲の整数の乱数を生成します",
    "global.destroyEntity(entityName) - 指定したエンティティを削除します",
    "this.hasComponent(className) - コンポーネントのアタッチ状況を確認します(bool)",
    "this.detachComponent(className) - コンポーネントを取り外します",
    "this.getName() - 自身のエンティティ名を取得します",
    "this.getChildren() - 子エンティティ名の一覧をカンマ区切りで取得します",
    "global.time() - 現在のシステム時刻(ミリ秒の下位桁)を取得します",
    "global.abs(value) - 絶対値を計算します",
    "global.max(a, b) - 大きい方の値を返します",
    "global.min(a, b) - 小さい方の値を返します",
    "global.exists(entityName) - エンティティが存在するか確認します(bool)",
    "this.destroy() - 自身(エンティティ)を削除します",
    "global.sin(angle) - サイン（ラジアン）",
    "global.cos(angle) - コサイン（ラジアン）",
    "global.tan(angle) - タンジェント（ラジアン）",
];

// 📌 [拡張性向上] 呼び出し情報をまとめることで、将来引数が増えても関数シグネチャの変更が不要になります
pub struct NativeCallContext<'a> {
    pub runtime: &'a HotRuntime,
    pub args: &'a [Value],
    pub entity_name: &'a str,
    pub caller_class_name: &'a str,
}

// 📌 [拡張性向上] 全てのネイティブ関数が準拠する型シグネチャ
type NativeFunc = fn(NativeCallContext) -> Result<Value, Value>;

// 📌 [可読性向上] メソッド名と実際の関数のマッピングを管理するレジストリ
struct NativeRegistry {
    global_methods: HashMap<&'static str, NativeFunc>,
    this_methods: HashMap<&'static str, NativeFunc>,
    child_methods: HashMap<&'static str, NativeFunc>,
}

impl NativeRegistry {
    fn new() -> Self {
        let mut reg = Self {
            global_methods: HashMap::new(),
            this_methods: HashMap::new(),
            child_methods: HashMap::new(),
        };
        reg.register_global();
        reg.register_this();
        reg.register_child();
        reg
    }

    // ここに新しい関数を追加するだけで機能拡張が完了します
    fn register_global(&mut self) {
        self.global_methods.insert("log", global_log);
        self.global_methods.insert("random", global_random);
        self.global_methods.insert("time", global_time);
        self.global_methods.insert("abs", global_abs);
        self.global_methods.insert("max", global_max);
        self.global_methods.insert("min", global_min);
        self.global_methods.insert("exists", global_exists);
        self.global_methods
            .insert("destroyEntity", global_destroy_entity);
        self.global_methods.insert("sin", global_sin);
        self.global_methods.insert("cos", global_cos);
        self.global_methods.insert("tan", global_tan);
        self.global_methods.insert("getChild", global_get_child);
        self.global_methods
            .insert("createEntity", global_create_entity);
    }

    fn register_this(&mut self) {
        self.this_methods.insert("destroy", this_destroy);
        self.this_methods.insert("hasComponent", this_has_component);
        self.this_methods
            .insert("detachComponent", this_detach_component);
        self.this_methods.insert("getName", this_get_name);
        self.this_methods.insert("getChildren", this_get_children);
        self.this_methods.insert("getComponent", this_get_component);
        self.this_methods.insert("getParent", this_get_parent);
    }

    fn register_child(&mut self) {
        self.child_methods
            .insert("attachComponent", child_attach_component);
    }
}

// 📌 [パフォーマンス] レジストリをシングルトンとして保持し、毎回の生成コストを削減します
static REGISTRY: OnceLock<NativeRegistry> = OnceLock::new();

fn get_registry() -> &'static NativeRegistry {
    REGISTRY.get_or_init(NativeRegistry::new)
}

impl HotRuntime {
    pub(crate) fn check_dependency_declared(&self, caller_class: &str, target_class: &str) -> bool {
        if caller_class.is_empty() || caller_class == target_class {
            return true;
        }
        let bp = self.blueprint.read().unwrap();
        if let Some(dep) = bp.dependencies.get(caller_class) {
            dep.requires.contains(&target_class.to_string())
                || dep.require_parents.contains(&target_class.to_string())
                || dep.require_children.contains(&target_class.to_string())
        } else {
            false
        }
    }

    // 📌 [可読性向上] 巨大なmatch文を排除し、ハッシュマップからの動的ディスパッチに変更
    pub(crate) fn try_execute_native_method(
        &self,
        obj_name: &str,
        method_name: &str,
        args: &[Value],
        entity_name: &str,
        caller_class_name: &str,
    ) -> Option<Result<Value, Value>> {
        let registry = get_registry();

        let func = match obj_name {
            "global" => registry.global_methods.get(method_name),
            "this" => registry.this_methods.get(method_name),
            "child" => registry.child_methods.get(method_name),
            _ => None,
        };

        func.map(|f| {
            let ctx = NativeCallContext {
                runtime: self,
                args,
                entity_name,
                caller_class_name,
            };
            f(ctx)
        })
    }
}

// =========================================================================
// 📌 個別関数の実装 (単一責任の原則に従い、各関数の責務を分離)
// =========================================================================

// --- Global Methods ---

fn global_log(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(msg) = ctx.args.first() {
        let msg_str = match msg {
            Value::String(s) => s.clone(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".to_string(),
            Value::Array(a) => format!("[Array length={}]", a.read().unwrap().len()),
            Value::Dict(d) => format!("[Dict size={}]", d.read().unwrap().len()),
            Value::Instance(c, id, _) => format!("[Instance {}#{}]", c, id),
        };
        println!("📜 [LOG] {}", msg_str);
        return Ok(Value::Null);
    }
    Err(Value::String("Invalid arguments for log".into()))
}

fn global_random(ctx: NativeCallContext) -> Result<Value, Value> {
    if ctx.args.len() >= 2 {
        if let (Value::Int(min), Value::Int(max)) = (&ctx.args[0], &ctx.args[1]) {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos();
            let range = (max - min).abs() + 1;
            let rand_val = min + (nanos as i32 % range);
            return Ok(Value::Int(rand_val));
        }
    }
    Err(Value::String("Invalid arguments for random".into()))
}

fn global_time(_ctx: NativeCallContext) -> Result<Value, Value> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let safe_ms = (ms % 1_000_000_000) as i32;
    Ok(Value::Int(safe_ms))
}

fn global_abs(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(arg) = ctx.args.first() {
        match arg {
            Value::Int(v) => return Ok(Value::Int(v.abs())),
            Value::Float(f) => return Ok(Value::Float(f.abs())),
            _ => return Err(Value::String("Invalid arguments for abs".into())),
        }
    }
    Err(Value::String("Invalid arguments for abs".into()))
}

fn global_max(ctx: NativeCallContext) -> Result<Value, Value> {
    if ctx.args.len() >= 2 {
        if let (Value::Int(a), Value::Int(b)) = (&ctx.args[0], &ctx.args[1]) {
            return Ok(Value::Int(*a.max(b)));
        } else if let (Value::Float(a), Value::Float(b)) = (&ctx.args[0], &ctx.args[1]) {
            return Ok(Value::Float(a.max(*b)));
        }
    }
    Err(Value::String("Invalid arguments for max".into()))
}

fn global_min(ctx: NativeCallContext) -> Result<Value, Value> {
    if ctx.args.len() >= 2 {
        if let (Value::Int(a), Value::Int(b)) = (&ctx.args[0], &ctx.args[1]) {
            return Ok(Value::Int(*a.min(b)));
        } else if let (Value::Float(a), Value::Float(b)) = (&ctx.args[0], &ctx.args[1]) {
            return Ok(Value::Float(a.min(*b)));
        }
    }
    Err(Value::String("Invalid arguments for min".into()))
}

fn global_exists(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(target_entity)) = ctx.args.first() {
        let ents = ctx.runtime.entities.read().unwrap();
        return Ok(Value::Bool(ents.contains_key(target_entity)));
    }
    Err(Value::String("Invalid arguments for exists".into()))
}

fn global_destroy_entity(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(target_entity)) = ctx.args.first() {
        let mut ents = ctx.runtime.entities.write().unwrap();
        if ents.remove(target_entity).is_some() {
            if ctx.runtime.is_trace_basic_enabled() {
                ctx.runtime
                    .add_trace("DESTROY_ENTITY", target_entity, ctx.entity_name);
            }
            return Ok(Value::Int(1));
        }
        return Ok(Value::Int(0));
    }
    Err(Value::String("Invalid arguments for destroyEntity".into()))
}

fn global_sin(ctx: NativeCallContext) -> Result<Value, Value> {
    apply_trig(ctx, f32::sin)
}

fn global_cos(ctx: NativeCallContext) -> Result<Value, Value> {
    apply_trig(ctx, f32::cos)
}

fn global_tan(ctx: NativeCallContext) -> Result<Value, Value> {
    apply_trig(ctx, f32::tan)
}

fn apply_trig(ctx: NativeCallContext, func: fn(f32) -> f32) -> Result<Value, Value> {
    if let Some(arg) = ctx.args.first() {
        let f = match arg {
            Value::Int(i) => *i as f32,
            Value::Float(fl) => *fl,
            _ => return Err(Value::String("Invalid arguments for trigonometry".into())),
        };
        return Ok(Value::Float(func(f)));
    }
    Err(Value::String("Invalid arguments for trigonometry".into()))
}

fn global_get_child(ctx: NativeCallContext) -> Result<Value, Value> {
    if ctx.args.len() >= 2 {
        if let (Value::String(child_name), Value::String(c_name)) = (&ctx.args[0], &ctx.args[1]) {
            if !ctx
                .runtime
                .check_dependency_declared(ctx.caller_class_name, c_name)
            {
                return Err(Value::String(format!(
                    "Dependency Error: '{}' must declare dependency on '{}' to access it via getChild.",
                    ctx.caller_class_name, c_name
                )));
            }

            let resolved_child_name = match ctx
                .runtime
                .resolve_child_entity_name(ctx.entity_name, child_name)
            {
                Ok(name) => name,
                Err(msg) => return Err(Value::String(msg)),
            };

            let ents = ctx.runtime.entities.read().unwrap();
            if let Some(child_ent) = ents.get(&resolved_child_name) {
                if let Some(inst) = child_ent.components.get(c_name) {
                    if ctx.runtime.is_trace_basic_enabled() {
                        let label = match inst {
                            Value::Instance(c, id, _) => format!("[Instance {}#{}]", c, id),
                            _ => "Unknown".into(),
                        };
                        ctx.runtime.add_trace(
                            "GET_CHILD",
                            c_name,
                            &format!("{} -> {}", resolved_child_name, label),
                        );
                    }
                    return Ok(inst.clone());
                }
            }
            return Err(Value::String(format!(
                "Child component '{}' not found in '{}'",
                c_name, child_name
            )));
        }
    }
    Err(Value::String("Invalid arguments for getChild".into()))
}

fn global_create_entity(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(new_entity_name)) = ctx.args.first() {
        match ctx
            .runtime
            .create_entity_inner(new_entity_name, Some(ctx.entity_name.to_string()))
        {
            Ok(created_full_name) => {
                if ctx.runtime.is_trace_basic_enabled() {
                    ctx.runtime
                        .add_trace("CREATE_ENTITY", &created_full_name, ctx.entity_name);
                }
                return Ok(Value::Int(1));
            }
            Err(_) => return Ok(Value::Int(0)),
        }
    }
    Err(Value::String("Invalid arguments for createEntity".into()))
}

// --- This Methods ---

fn this_destroy(ctx: NativeCallContext) -> Result<Value, Value> {
    let mut ents = ctx.runtime.entities.write().unwrap();
    if ents.remove(ctx.entity_name).is_some() {
        if ctx.runtime.is_trace_basic_enabled() {
            ctx.runtime
                .add_trace("DESTROY_ENTITY", ctx.entity_name, "self");
        }
        return Ok(Value::Int(1));
    }
    Ok(Value::Int(0))
}

fn this_has_component(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(c_name)) = ctx.args.first() {
        if !ctx
            .runtime
            .check_dependency_declared(ctx.caller_class_name, c_name)
        {
            return Err(Value::String(format!(
                "Dependency Error: '{}' must declare dependency on '{}' to check it.",
                ctx.caller_class_name, c_name
            )));
        }
        let ents = ctx.runtime.entities.read().unwrap();
        if let Some(entity) = ents.get(ctx.entity_name) {
            return Ok(Value::Bool(entity.components.contains_key(c_name)));
        }
        return Ok(Value::Bool(false));
    }
    Err(Value::String("Invalid arguments for hasComponent".into()))
}

fn this_detach_component(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(c_name)) = ctx.args.first() {
        if !ctx
            .runtime
            .check_dependency_declared(ctx.caller_class_name, c_name)
        {
            return Err(Value::String(format!(
                "Dependency Error: '{}' must declare dependency on '{}' to detach it.",
                ctx.caller_class_name, c_name
            )));
        }
        if ctx.runtime.detach_component(ctx.entity_name, c_name) {
            return Ok(Value::Int(1));
        }
        return Ok(Value::Int(0));
    }
    Err(Value::String(
        "Invalid arguments for detachComponent".into(),
    ))
}

fn this_get_name(ctx: NativeCallContext) -> Result<Value, Value> {
    Ok(Value::String(ctx.entity_name.to_string()))
}

fn this_get_children(ctx: NativeCallContext) -> Result<Value, Value> {
    let ents = ctx.runtime.entities.read().unwrap();
    if let Some(entity) = ents.get(ctx.entity_name) {
        return Ok(Value::String(entity.children.join(",")));
    }
    Ok(Value::String(String::new()))
}

fn this_get_component(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(c_name)) = ctx.args.first() {
        if !ctx
            .runtime
            .check_dependency_declared(ctx.caller_class_name, c_name)
        {
            return Err(Value::String(format!(
                "Dependency Error: '{}' must declare dependency on '{}' to access it.",
                ctx.caller_class_name, c_name
            )));
        }

        let ents = ctx.runtime.entities.read().unwrap();
        if let Some(entity) = ents.get(ctx.entity_name) {
            if let Some(inst) = entity.components.get(c_name) {
                if ctx.runtime.is_trace_basic_enabled() {
                    let label = match inst {
                        Value::Instance(c, id, _) => format!("[Instance {}#{}]", c, id),
                        _ => "Unknown".into(),
                    };
                    ctx.runtime.add_trace(
                        "GET_COMPONENT",
                        c_name,
                        &format!("{} -> {}", ctx.entity_name, label),
                    );
                }
                return Ok(inst.clone());
            }
        }
        return Err(Value::String(format!("Component '{}' not found", c_name)));
    }
    Err(Value::String("Invalid arguments for getComponent".into()))
}

fn this_get_parent(ctx: NativeCallContext) -> Result<Value, Value> {
    if let Some(Value::String(c_name)) = ctx.args.first() {
        if !ctx
            .runtime
            .check_dependency_declared(ctx.caller_class_name, c_name)
        {
            return Err(Value::String(format!(
                "Dependency Error: '{}' must declare dependency on '{}' to access parent.",
                ctx.caller_class_name, c_name
            )));
        }

        let ents = ctx.runtime.entities.read().unwrap();
        if let Some(entity) = ents.get(ctx.entity_name) {
            if let Some(ref p_name) = entity.parent_name {
                if let Some(parent_ent) = ents.get(p_name) {
                    if let Some(inst) = parent_ent.components.get(c_name) {
                        if ctx.runtime.is_trace_basic_enabled() {
                            let label = match inst {
                                Value::Instance(c, id, _) => format!("[Instance {}#{}]", c, id),
                                _ => "Unknown".into(),
                            };
                            ctx.runtime.add_trace(
                                "GET_PARENT",
                                c_name,
                                &format!("{} -> {}", p_name, label),
                            );
                        }
                        return Ok(inst.clone());
                    }
                }
            }
        }
        return Err(Value::String(format!(
            "Parent component '{}' not found",
            c_name
        )));
    }
    Err(Value::String("Invalid arguments for getParent".into()))
}

// --- Child Methods ---

fn child_attach_component(ctx: NativeCallContext) -> Result<Value, Value> {
    if ctx.args.len() >= 2 {
        if let (Value::String(child_name), Value::String(c_name)) = (&ctx.args[0], &ctx.args[1]) {
            if !ctx
                .runtime
                .check_dependency_declared(ctx.caller_class_name, c_name)
            {
                return Err(Value::String(format!(
                    "Dependency Error: '{}' must declare dependency on '{}' to attach it to a child.",
                    ctx.caller_class_name, c_name
                )));
            }

            let resolved_child_name = match ctx
                .runtime
                .resolve_child_entity_name(ctx.entity_name, child_name)
            {
                Ok(name) => name,
                Err(msg) => return Err(Value::String(msg)),
            };
            if ctx
                .runtime
                .attach_component(&resolved_child_name, c_name)
                .is_ok()
            {
                return Ok(Value::Int(1));
            }
            return Ok(Value::Int(0));
        }
    }
    Ok(Value::Int(0))
}
