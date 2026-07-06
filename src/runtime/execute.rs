use super::{ExecResult, HotRuntime, Value};
use crate::ast::*;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

/// 📌 [リファクタリング] Parameter Object Pattern
/// 実行時に必要な不変の環境コンテキストを構造体にまとめます。
/// これにより引数の多すぎる関数（clippy::too_many_arguments）を解消し、
/// 将来的なコンテキスト情報（例: コールスタック情報など）の追加を容易にします。
#[derive(Clone, Copy)]
pub(crate) struct EvalEnv<'a> {
    pub task_id: Option<u64>,
    pub context: &'a Arc<RwLock<HashMap<String, Value>>>,
    pub entity_name: &'a str,
}

impl HotRuntime {
    /// 値を文字列表現に変換する共通ヘルパー関数
    pub(crate) fn format_val_to_string(v: &Value) -> String {
        match v {
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".to_string(),
            Value::Array(a) => format!("[Array length={}]", a.read().unwrap().len()),
            Value::Dict(d) => format!("[Dict size={}]", d.read().unwrap().len()),
            Value::Instance(c, i, _) => format!("[Instance {}#{}]", c, i),
        }
    }

    /// コンポーネントの公開メソッド（または send によるステートイベント）を外部から同期実行するエントリーポイント
    pub fn execute_component_method(
        &self,
        task_id: Option<u64>,
        entity_name: &str,
        class_name: &str,
        method_name: &str,
        args: Vec<Value>,
    ) -> Value {
        if self.is_trace_basic_enabled() {
            self.add_trace(
                "ENTRY",
                &format!("{}@{}", method_name, entity_name),
                &format!(
                    "{:?}",
                    args.iter().map(Self::value_label).collect::<Vec<_>>()
                ),
            );
        }

        let target_instance = {
            let ents = self.entities.read().unwrap();
            if let Some(entity) = ents.get(entity_name) {
                if let Some(Value::Instance(c_name, instance_id, inst_ctx)) =
                    entity.components.get(class_name)
                {
                    Some((c_name.clone(), *instance_id, Arc::clone(inst_ctx)))
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some((c_name, instance_id, inst_ctx)) = target_instance {
            let receiver_label = Self::instance_label(&c_name, instance_id);
            let current_state_full = inst_ctx.read().unwrap().get("__state").cloned();
            let mut current_state_machine = None;

            if let Some(Value::String(ref state_full_name)) = current_state_full {
                let parts: Vec<&str> = state_full_name.split("::").collect();
                if parts.len() == 2 {
                    current_state_machine = Some(parts[0].to_string());
                }
            }

            // 環境コンテキストの構築
            let env = EvalEnv {
                task_id,
                context: &inst_ctx,
                entity_name,
            };

            // 特殊メソッド "send": ステートマシンへのイベント送信処理
            if method_name == "send" {
                if let Some(Value::String(event_name)) = args.first() {
                    let event_args = &args[1..];
                    if current_state_machine.is_some() {
                        let state_full_name = current_state_full.unwrap();
                        let parts: Vec<&str> = if let Value::String(ref s) = state_full_name {
                            s.split("::").collect()
                        } else {
                            vec![]
                        };

                        if parts.len() == 2 {
                            let binding_opt = {
                                let bp = self.blueprint.read().unwrap();
                                bp.states
                                    .get(parts[0])
                                    .and_then(|s| s.items.get(parts[1]))
                                    .and_then(|i| i.bindings.get(event_name).cloned())
                            };

                            if let Some(binding) = binding_opt {
                                let mut method_locals = HashMap::new();
                                for (i, (_, arg_name)) in binding.args.iter().enumerate() {
                                    if i < event_args.len() {
                                        method_locals
                                            .insert(arg_name.clone(), event_args[i].clone());
                                    }
                                }
                                if self.is_trace_basic_enabled() {
                                    self.add_trace(
                                        "STATE_EVENT",
                                        &format!("send({}) -> {:?}", event_name, state_full_name),
                                        entity_name,
                                    );
                                }

                                match self.execute_statements(
                                    env,
                                    &binding.statements,
                                    &mut method_locals,
                                ) {
                                    ExecResult::Return(v) | ExecResult::Normal(v) => return v,
                                    ExecResult::Throw(e) => return e,
                                }
                            }
                        }
                    }
                    return Value::Null;
                }
            }

            // 通常のクラスメソッドの実行
            let method_opt = self
                .blueprint
                .read()
                .unwrap()
                .classes
                .get(&c_name)
                .and_then(|c| c.methods.get(method_name).cloned());

            if let Some(method) = method_opt {
                if method.visibility == Visibility::Private {
                    if self.is_trace_basic_enabled() {
                        self.add_trace(
                            "ERROR",
                            &format!("{}.{}", receiver_label, method_name),
                            "Method is private",
                        );
                    }
                    return Value::String(format!("Method '{}' is private", method_name));
                }

                if self.is_trace_basic_enabled() {
                    self.add_trace(
                        "RECEIVER",
                        &format!("{}.{}", receiver_label, method_name),
                        entity_name,
                    );
                }

                let mut method_locals = HashMap::new();
                for (i, (_, arg_name)) in method.args.iter().enumerate() {
                    if i < args.len() {
                        let value = args[i].clone();
                        self.trace_arg_bind(arg_name, &value);
                        method_locals.insert(arg_name.clone(), value);
                    }
                }

                match self.execute_statements(env, &method.statements, &mut method_locals) {
                    ExecResult::Return(v) | ExecResult::Normal(v) => {
                        if self.is_trace_basic_enabled() {
                            self.add_trace(
                                "RETURN",
                                &format!("{}.{}", receiver_label, method_name),
                                &Self::value_label(&v),
                            );
                        }
                        v
                    }
                    ExecResult::Throw(e) => {
                        if self.is_trace_basic_enabled() {
                            self.add_trace(
                                "THROW",
                                &format!("{}.{}", receiver_label, method_name),
                                &Self::value_label(&e),
                            );
                        }
                        e
                    }
                }
            } else {
                Value::Null
            }
        } else {
            Value::Null
        }
    }

    /// 抽象構文木（AST）のステートメントリストを順次評価実行する制御ループ
    pub(crate) fn execute_statements(
        &self,
        env: EvalEnv,
        stmts: &[Statement],
        locals: &mut HashMap<String, Value>,
    ) -> ExecResult {
        for stmt in stmts {
            let delay = { *self.speed_ms.read().unwrap() };
            if delay > 0 {
                thread::sleep(Duration::from_millis(delay));
            }

            if let Some(tid) = env.task_id {
                let is_cancelled = {
                    let tasks = self.active_tasks.read().unwrap();
                    tasks
                        .get(&tid)
                        .map(|t| t.cancel_flag.load(Ordering::Relaxed))
                        .unwrap_or(false)
                };
                if is_cancelled {
                    if self.is_trace_basic_enabled() {
                        self.add_trace("ERROR", env.entity_name, "Execution Cancelled");
                    }
                    return ExecResult::Throw(Value::String("Execution Cancelled".into()));
                }
            }

            match stmt {
                Statement::ExpressionStmt(expr) => {
                    if let Err(e) = self.eval_expr(env, expr, locals) {
                        return ExecResult::Throw(e);
                    }
                }
                Statement::Assignment(left, right) => {
                    if let Err(e) = self.execute_assignment(env, left, right, locals) {
                        return ExecResult::Throw(e);
                    }
                }
                Statement::If(cond, then_block, else_block) => {
                    let cond_val = match self.eval_expr(env, cond, locals) {
                        Ok(v) => v,
                        Err(e) => return ExecResult::Throw(e),
                    };
                    if self.is_trace_verbose_enabled() {
                        self.add_trace("IF_COND", "condition", &Self::value_label(&cond_val));
                    }
                    let res = if cond_val == Value::Bool(true) || cond_val == Value::Int(1) {
                        self.execute_statements(env, then_block, locals)
                    } else {
                        self.execute_statements(env, else_block, locals)
                    };
                    if !matches!(res, ExecResult::Normal(_)) {
                        return res;
                    }
                }
                Statement::Switch(cond_expr, cases) => {
                    let cond_val = match self.eval_expr(env, cond_expr, locals) {
                        Ok(v) => v,
                        Err(e) => return ExecResult::Throw(e),
                    };

                    for (case_expr, case_stmts) in cases {
                        let case_val = match self.eval_expr(env, case_expr, locals) {
                            Ok(v) => v,
                            Err(e) => return ExecResult::Throw(e),
                        };

                        if cond_val == case_val {
                            let res = self.execute_statements(env, case_stmts, locals);
                            if !matches!(res, ExecResult::Normal(_)) {
                                return res;
                            }
                            break;
                        }
                    }
                }
                Statement::While(cond, body) => loop {
                    let cond_val = match self.eval_expr(env, cond, locals) {
                        Ok(v) => v,
                        Err(e) => return ExecResult::Throw(e),
                    };
                    if cond_val != Value::Bool(true) && cond_val != Value::Int(1) {
                        break;
                    }
                    let res = self.execute_statements(env, body, locals);
                    if !matches!(res, ExecResult::Normal(_)) {
                        return res;
                    }
                },
                Statement::For(init, cond, update, body) => {
                    let res = self.execute_statements(env, std::slice::from_ref(init), locals);
                    if !matches!(res, ExecResult::Normal(_)) {
                        return res;
                    }
                    loop {
                        let cond_val = match self.eval_expr(env, cond, locals) {
                            Ok(v) => v,
                            Err(e) => return ExecResult::Throw(e),
                        };
                        if cond_val != Value::Bool(true) && cond_val != Value::Int(1) {
                            break;
                        }
                        let res = self.execute_statements(env, body, locals);
                        if !matches!(res, ExecResult::Normal(_)) {
                            return res;
                        }

                        let res_update =
                            self.execute_statements(env, std::slice::from_ref(update), locals);
                        if !matches!(res_update, ExecResult::Normal(_)) {
                            return res_update;
                        }
                    }
                }
                Statement::Return(expr) => {
                    return ExecResult::Return(
                        self.eval_expr(env, expr, locals).unwrap_or(Value::Null),
                    );
                }
                Statement::ReturnVoid => {
                    return ExecResult::Return(Value::Null);
                }
                Statement::Throw(expr) => {
                    return ExecResult::Throw(
                        self.eval_expr(env, expr, locals).unwrap_or(Value::Null),
                    );
                }
                Statement::TryCatch(try_block, catch_var, catch_block) => {
                    let mut try_locals = locals.clone();
                    let try_result = self.execute_statements(env, try_block, &mut try_locals);
                    if let ExecResult::Throw(err_val) = try_result {
                        let mut catch_locals = locals.clone();
                        catch_locals.insert(catch_var.clone(), err_val.clone());
                        self.trace_arg_bind(catch_var, &err_val);
                        let catch_result =
                            self.execute_statements(env, catch_block, &mut catch_locals);
                        if !matches!(catch_result, ExecResult::Normal(_)) {
                            return catch_result;
                        }
                    } else if !matches!(try_result, ExecResult::Normal(_)) {
                        return try_result;
                    }
                }
            }
        }
        ExecResult::Normal(Value::Null)
    }

    /// 代入構文の評価と実行ロジック
    fn execute_assignment(
        &self,
        env: EvalEnv,
        left: &Expression,
        right: &Expression,
        locals: &mut HashMap<String, Value>,
    ) -> Result<(), Value> {
        let r_val = self.eval_expr(env, right, locals)?;

        match left {
            Expression::Identifier(name) => {
                let is_field = env.context.read().unwrap().contains_key(name);
                if is_field {
                    let cls_name = match env.context.read().unwrap().get("__class") {
                        Some(Value::String(n)) => n.clone(),
                        _ => "".into(),
                    };
                    let bp = self.blueprint.read().unwrap();
                    if let Some(cls) = bp.classes.get(&cls_name) {
                        if let Some(field_decl) = cls.fields.get(name) {
                            if field_decl.is_const {
                                return Err(Value::String(format!(
                                    "Cannot reassign const field '{}'",
                                    name
                                )));
                            }
                        }
                    }
                    drop(bp);
                    env.context
                        .write()
                        .unwrap()
                        .insert(name.clone(), r_val.clone());
                    self.trace_var_write("field", name, &r_val);
                } else {
                    locals.insert(name.clone(), r_val.clone());
                    self.trace_var_write("local", name, &r_val);
                }
            }
            Expression::IndexAccess(target_expr, idx_expr) => {
                let target_val = self.eval_expr(env, target_expr, locals)?;
                let idx_val = self.eval_expr(env, idx_expr, locals)?;

                match target_val {
                    Value::Array(arc_vec) => {
                        if let Value::Int(idx) = idx_val {
                            let mut vec = arc_vec.write().unwrap();
                            if idx >= 0 && (idx as usize) < vec.len() {
                                vec[idx as usize] = r_val.clone();
                                self.trace_var_write("array", &format!("[{}]", idx), &r_val);
                            } else {
                                return Err(Value::String("Array index out of bounds".into()));
                            }
                        } else {
                            return Err(Value::String("Array index must be an integer".into()));
                        }
                    }
                    Value::Dict(arc_map) => {
                        let key_str = Self::format_val_to_string(&idx_val);
                        arc_map
                            .write()
                            .unwrap()
                            .insert(key_str.clone(), r_val.clone());
                        self.trace_var_write("dict", &format!("[\"{}\"]", key_str), &r_val);
                    }
                    _ => return Err(Value::String("Target is not an array or dict".into())),
                }
            }
            Expression::PropertyAccess(obj, prop) => {
                let target_val = self.eval_expr(env, obj, locals)?;
                if let Value::Instance(cls_name, instance_id, inst_ctx) = target_val {
                    let is_this = {
                        let ctx = env.context.read().unwrap();
                        if let Some(Value::Int(this_id)) = ctx.get("__id") {
                            *this_id as u64 == instance_id
                        } else {
                            false
                        }
                    };
                    if prop == "state" {
                        if let Value::String(new_state_full) = &r_val {
                            self.transition_state(
                                env.task_id,
                                env.entity_name,
                                &cls_name,
                                &inst_ctx,
                                new_state_full,
                                !is_this,
                            )?;
                        }
                        return Ok(());
                    }
                    if !is_this {
                        return Err(Value::String(format!(
                            "Field '{}' is private and cannot be modified from outside",
                            prop
                        )));
                    }
                    let bp = self.blueprint.read().unwrap();
                    if let Some(cls) = bp.classes.get(&cls_name) {
                        if let Some(field_decl) = cls.fields.get(prop) {
                            if field_decl.is_const {
                                return Err(Value::String(format!(
                                    "Cannot reassign const field '{}'",
                                    prop
                                )));
                            }
                        }
                    }
                    drop(bp);
                    inst_ctx
                        .write()
                        .unwrap()
                        .insert(prop.clone(), r_val.clone());
                    if self.is_trace_verbose_enabled() {
                        let target =
                            format!("{}.{}", Self::instance_label(&cls_name, instance_id), prop);
                        self.trace_var_write("prop", &target, &r_val);
                    }
                } else {
                    return Err(Value::String("Target is not an instance".into()));
                }
            }
            _ => return Err(Value::String("Invalid assignment target".into())),
        }
        Ok(())
    }

    /// AST表現の「式」を評価するハブ
    pub(crate) fn eval_expr(
        &self,
        env: EvalEnv,
        expr: &Expression,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        match expr {
            Expression::LiteralInt(i) => Ok(Value::Int(*i)),
            Expression::LiteralFloat(f) => Ok(Value::Float(*f)),
            Expression::LiteralString(s) => Ok(Value::String(s.clone())),
            Expression::LiteralBool(b) => Ok(Value::Bool(*b)),
            Expression::LiteralNull => Ok(Value::Null),
            Expression::ArrayLiteral(elements) => self.eval_array_literal(env, elements, locals),
            Expression::DictLiteral(elements) => self.eval_dict_literal(env, elements, locals),
            Expression::NewArray(elem_type, size_expr) => {
                self.eval_new_array(env, elem_type, size_expr, locals)
            }
            Expression::IndexAccess(target_expr, idx_expr) => {
                self.eval_index_access(env, target_expr, idx_expr, locals)
            }
            Expression::Identifier(n) => self.eval_identifier(env, n, locals),
            Expression::PropertyAccess(obj, prop) => {
                self.eval_property_access(env, obj, prop, locals)
            }
            Expression::Cast(expr, target_type) => self.eval_cast(env, expr, target_type, locals),
            Expression::BinaryOp(left, op, right) => {
                self.eval_binary_op(env, left, op, right, locals)
            }
            Expression::MethodCall(obj, method_name, args) => {
                self.eval_method_call(env, obj, method_name, args, locals)
            }
        }
    }

    fn eval_array_literal(
        &self,
        env: EvalEnv,
        elements: &[Expression],
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let mut vec = Vec::new();
        for el in elements {
            vec.push(self.eval_expr(env, el, locals)?);
        }
        Ok(Value::Array(Arc::new(RwLock::new(vec))))
    }

    fn eval_dict_literal(
        &self,
        env: EvalEnv,
        elements: &[(Expression, Expression)],
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let mut map = HashMap::new();
        for (k_expr, v_expr) in elements {
            let k_val = self.eval_expr(env, k_expr, locals)?;
            let v_val = self.eval_expr(env, v_expr, locals)?;
            let k_str = Self::format_val_to_string(&k_val);
            map.insert(k_str, v_val);
        }
        Ok(Value::Dict(Arc::new(RwLock::new(map))))
    }

    fn eval_new_array(
        &self,
        env: EvalEnv,
        elem_type: &TypeDecl,
        size_expr: &Expression,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let size_val = self.eval_expr(env, size_expr, locals)?;
        if let Value::Int(size) = size_val {
            if size < 0 {
                return Err(Value::String("Array size cannot be negative".into()));
            }
            let default_val = match elem_type {
                TypeDecl::Int => Value::Int(0),
                TypeDecl::Float => Value::Float(0.0),
                TypeDecl::Bool => Value::Bool(false),
                TypeDecl::String => Value::String(String::new()),
                _ => Value::Null,
            };
            let vec = vec![default_val; size as usize];
            Ok(Value::Array(Arc::new(RwLock::new(vec))))
        } else {
            Err(Value::String("Array size must be an integer".into()))
        }
    }

    fn eval_index_access(
        &self,
        env: EvalEnv,
        target_expr: &Expression,
        idx_expr: &Expression,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let target_val = self.eval_expr(env, target_expr, locals)?;
        let idx_val = self.eval_expr(env, idx_expr, locals)?;

        match target_val {
            Value::Array(arc_vec) => {
                if let Value::Int(idx) = idx_val {
                    let vec = arc_vec.read().unwrap();
                    if idx >= 0 && (idx as usize) < vec.len() {
                        Ok(vec[idx as usize].clone())
                    } else {
                        Err(Value::String("Array index out of bounds".into()))
                    }
                } else {
                    Err(Value::String("Array index must be an integer".into()))
                }
            }
            Value::Dict(arc_map) => {
                let key_str = Self::format_val_to_string(&idx_val);
                let map = arc_map.read().unwrap();
                if let Some(val) = map.get(&key_str) {
                    Ok(val.clone())
                } else {
                    Ok(Value::Null)
                }
            }
            _ => Err(Value::String("Target is not an array or dict".into())),
        }
    }

    fn eval_identifier(
        &self,
        env: EvalEnv,
        n: &str,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        if let Some(v) = locals.get(n) {
            let value = v.clone();
            self.trace_var_read("local", n, &value);
            return Ok(value);
        }
        if n == "this" {
            let this_info = {
                let ctx = env.context.read().unwrap();
                let class_name = match ctx.get("__class") {
                    Some(Value::String(name)) => name.clone(),
                    _ => return Err(Value::String("Invalid this context".into())),
                };
                let instance_id = match ctx.get("__id") {
                    Some(Value::Int(id)) => *id as u64,
                    _ => return Err(Value::String("Invalid this context".into())),
                };
                (class_name, instance_id)
            };
            let this_value =
                Value::Instance(this_info.0.clone(), this_info.1, Arc::clone(env.context));
            self.trace_this_read(&this_info.0, this_info.1, &this_value);
            return Ok(this_value);
        }
        let field_value = { env.context.read().unwrap().get(n).cloned() };
        if let Some(value) = field_value {
            self.trace_var_read("field", n, &value);
            return Ok(value);
        }
        Ok(Value::Null)
    }

    fn eval_property_access(
        &self,
        env: EvalEnv,
        obj: &Expression,
        prop: &str,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        if let Expression::Identifier(obj_name) = obj {
            let bp = self.blueprint.read().unwrap();
            if bp.states.contains_key(obj_name) {
                return Ok(Value::String(format!("{}::{}", obj_name, prop)));
            }
        }
        let obj_val = self.eval_expr(env, obj, locals)?;
        if let Value::Instance(cls_name, instance_id, inst_ctx) = obj_val {
            let is_this = {
                let ctx = env.context.read().unwrap();
                if let Some(Value::Int(this_id)) = ctx.get("__id") {
                    *this_id as u64 == instance_id
                } else {
                    false
                }
            };
            if prop == "state" {
                let st = inst_ctx
                    .read()
                    .unwrap()
                    .get("__state")
                    .cloned()
                    .unwrap_or(Value::Null);
                return Ok(st);
            }
            if !is_this {
                return Err(Value::String(format!(
                    "Field '{}' is private and cannot be accessed from outside",
                    prop
                )));
            }
            let prop_value = { inst_ctx.read().unwrap().get(prop).cloned() };
            if let Some(value) = prop_value {
                if self.is_trace_verbose_enabled() {
                    let target =
                        format!("{}.{}", Self::instance_label(&cls_name, instance_id), prop);
                    self.trace_var_read("prop", &target, &value);
                }
                return Ok(value);
            }
            Ok(Value::Null)
        } else {
            Err(Value::String("Target is not an instance".into()))
        }
    }

    fn eval_cast(
        &self,
        env: EvalEnv,
        expr: &Expression,
        target_type: &TypeDecl,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let val = self.eval_expr(env, expr, locals)?;
        match target_type {
            TypeDecl::Int => match val {
                Value::Int(i) => Ok(Value::Int(i)),
                Value::Float(f) => Ok(Value::Int(f as i32)),
                Value::String(s) => s
                    .parse::<i32>()
                    .map(Value::Int)
                    .map_err(|_| Value::String("Cast error".into())),
                _ => Err(Value::String("Cannot cast to int".into())),
            },
            TypeDecl::Float => match val {
                Value::Int(i) => Ok(Value::Float(i as f32)),
                Value::Float(f) => Ok(Value::Float(f)),
                Value::String(s) => s
                    .parse::<f32>()
                    .map(Value::Float)
                    .map_err(|_| Value::String("Cast error".into())),
                _ => Err(Value::String("Cannot cast to float".into())),
            },
            TypeDecl::String => Ok(Value::String(Self::format_val_to_string(&val))),
            _ => Ok(val),
        }
    }

    fn eval_binary_op(
        &self,
        env: EvalEnv,
        left: &Expression,
        op: &str,
        right: &Expression,
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let l = self.eval_expr(env, left, locals)?;
        let r = self.eval_expr(env, right, locals)?;

        if op == "+" {
            if let Value::String(ls) = &l {
                return Ok(Value::String(format!(
                    "{}{}",
                    ls,
                    Self::format_val_to_string(&r)
                )));
            }
            if let Value::String(rs) = &r {
                return Ok(Value::String(format!(
                    "{}{}",
                    Self::format_val_to_string(&l),
                    rs
                )));
            }
        }

        if op == "==" {
            return Ok(Value::Bool(l == r));
        }
        if op == "!=" {
            return Ok(Value::Bool(l != r));
        }

        match (l, r) {
            (Value::Int(li), Value::Int(ri)) => {
                let result = match op {
                    "<=" => Value::Bool(li <= ri),
                    "<" => Value::Bool(li < ri),
                    ">=" => Value::Bool(li >= ri),
                    ">" => Value::Bool(li > ri),
                    "+" => Value::Int(li + ri),
                    "-" => Value::Int(li - ri),
                    "*" => Value::Int(li * ri),
                    "/" => {
                        if ri != 0 {
                            Value::Int(li / ri)
                        } else {
                            return Err(Value::String("Division by zero".into()));
                        }
                    }
                    _ => Value::Null,
                };
                Ok(result)
            }
            (Value::Float(lf), Value::Float(rf)) => {
                let result = match op {
                    "<=" => Value::Bool(lf <= rf),
                    "<" => Value::Bool(lf < rf),
                    "+" => Value::Float(lf + rf),
                    "-" => Value::Float(lf - rf),
                    "*" => Value::Float(lf * rf),
                    "/" => Value::Float(lf / rf),
                    _ => Value::Null,
                };
                Ok(result)
            }
            (Value::Int(li), Value::Float(rf)) => {
                let lf = li as f32;
                let result = match op {
                    "<=" => Value::Bool(lf <= rf),
                    "<" => Value::Bool(lf < rf),
                    "+" => Value::Float(lf + rf),
                    "-" => Value::Float(lf - rf),
                    "*" => Value::Float(lf * rf),
                    "/" => Value::Float(lf / rf),
                    _ => Value::Null,
                };
                Ok(result)
            }
            (Value::Float(lf), Value::Int(ri)) => {
                let rf = ri as f32;
                let result = match op {
                    "<=" => Value::Bool(lf <= rf),
                    "<" => Value::Bool(lf < rf),
                    "+" => Value::Float(lf + rf),
                    "-" => Value::Float(lf - rf),
                    "*" => Value::Float(lf * rf),
                    "/" => Value::Float(lf / rf),
                    _ => Value::Null,
                };
                Ok(result)
            }
            _ => Ok(Value::Null),
        }
    }

    /// メソッド呼び出し（MethodCall）の評価ディスパッチャ
    fn eval_method_call(
        &self,
        env: EvalEnv,
        obj: &Expression,
        method_name: &str,
        args: &[Expression],
        locals: &mut HashMap<String, Value>,
    ) -> Result<Value, Value> {
        let mut eval_args = Vec::new();
        for arg_expr in args {
            eval_args.push(self.eval_expr(env, arg_expr, locals)?);
        }

        let mut is_this_fallback = false;
        let mut this_cls_name = String::new();
        let mut this_instance_id = 0;

        if let Expression::Identifier(obj_name) = obj {
            if obj_name == "global" {
                let ctx = env.context.read().unwrap();
                if let Some(Value::String(cname)) = ctx.get("__class") {
                    let bp = self.blueprint.read().unwrap();
                    if let Some(cls) = bp.classes.get(cname) {
                        if cls.methods.contains_key(method_name) {
                            is_this_fallback = true;
                            this_cls_name = cname.clone();
                            this_instance_id = ctx
                                .get("__id")
                                .and_then(|v| {
                                    if let Value::Int(i) = v {
                                        Some(*i as u64)
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                        }
                    }
                }
            }
        }

        if let Expression::Identifier(obj_name) = obj {
            let caller_class_name = {
                let ctx = env.context.read().unwrap();
                match ctx.get("__class") {
                    Some(Value::String(c)) => c.clone(),
                    _ => String::new(),
                }
            };

            if let Some(result) = self.try_execute_native_method(
                obj_name,
                method_name,
                &eval_args,
                env.entity_name,
                &caller_class_name,
            ) {
                return result;
            }
        }

        let obj_val = if is_this_fallback {
            Value::Instance(this_cls_name, this_instance_id, Arc::clone(env.context))
        } else {
            self.eval_expr(env, obj, locals)?
        };

        match &obj_val {
            Value::Array(arc_vec) => {
                self.eval_array_builtin_method(method_name, &eval_args, arc_vec)
            }
            Value::Dict(arc_map) => self.eval_dict_builtin_method(method_name, &eval_args, arc_map),
            Value::Instance(cls_name, instance_id, inst_ctx) => self.eval_instance_method(
                env,
                cls_name,
                *instance_id,
                inst_ctx,
                method_name,
                &eval_args,
            ),
            _ => Err(Value::String(
                "Target is not an object supporting methods".into(),
            )),
        }
    }

    fn eval_array_builtin_method(
        &self,
        method_name: &str,
        eval_args: &[Value],
        arc_vec: &Arc<RwLock<Vec<Value>>>,
    ) -> Result<Value, Value> {
        match method_name {
            "length" => Ok(Value::Int(arc_vec.read().unwrap().len() as i32)),
            "push" => {
                if eval_args.len() == 1 {
                    arc_vec.write().unwrap().push(eval_args[0].clone());
                    Ok(Value::Null)
                } else {
                    Err(Value::String("Array.push takes exactly 1 argument".into()))
                }
            }
            _ => Err(Value::String(format!(
                "Method '{}' NOT FOUND in Array",
                method_name
            ))),
        }
    }

    fn eval_dict_builtin_method(
        &self,
        method_name: &str,
        eval_args: &[Value],
        arc_map: &Arc<RwLock<HashMap<String, Value>>>,
    ) -> Result<Value, Value> {
        match method_name {
            "has" => {
                if eval_args.len() == 1 {
                    let key = Self::format_val_to_string(&eval_args[0]);
                    Ok(Value::Bool(arc_map.read().unwrap().contains_key(&key)))
                } else {
                    Err(Value::String("Dict.has takes exactly 1 argument".into()))
                }
            }
            "remove" => {
                if eval_args.len() == 1 {
                    let key = Self::format_val_to_string(&eval_args[0]);
                    arc_map.write().unwrap().remove(&key);
                    Ok(Value::Null)
                } else {
                    Err(Value::String("Dict.remove takes exactly 1 argument".into()))
                }
            }
            "keys" => {
                let map = arc_map.read().unwrap();
                let mut keys = Vec::new();
                for k in map.keys() {
                    keys.push(Value::String(k.clone()));
                }
                Ok(Value::Array(Arc::new(RwLock::new(keys))))
            }
            _ => Err(Value::String(format!(
                "Method '{}' NOT FOUND in Dict",
                method_name
            ))),
        }
    }

    /// 📌 引数の数を7つに抑えつつ、呼び出し元と呼び出し先のコンテキストを綺麗に切り替えます
    fn eval_instance_method(
        &self,
        env: EvalEnv,
        cls_name: &str,
        instance_id: u64,
        inst_ctx: &Arc<RwLock<HashMap<String, Value>>>,
        method_name: &str,
        eval_args: &[Value],
    ) -> Result<Value, Value> {
        let receiver = Self::instance_label(cls_name, instance_id);

        let is_this_access = {
            let ctx = env.context.read().unwrap();
            if let Some(Value::Int(this_id)) = ctx.get("__id") {
                *this_id as u64 == instance_id
            } else {
                false
            }
        };

        let current_state_full = inst_ctx.read().unwrap().get("__state").cloned();
        let mut current_state_machine = None;

        if let Some(Value::String(ref state_full_name)) = current_state_full {
            let parts: Vec<&str> = state_full_name.split("::").collect();
            if parts.len() == 2 {
                current_state_machine = Some(parts[0].to_string());
            }
        }

        let target_entity_name =
            if let Some(Value::String(e_name)) = inst_ctx.read().unwrap().get("__entity") {
                e_name.clone()
            } else {
                env.entity_name.to_string()
            };

        // 新しい（メソッド実行用の）コンテキスト環境を構築
        let new_env = EvalEnv {
            task_id: env.task_id,
            context: inst_ctx,
            entity_name: &target_entity_name,
        };

        if method_name == "send" {
            if let Some(Value::String(event_name)) = eval_args.first() {
                let event_args = &eval_args[1..];
                if current_state_machine.is_some() {
                    let state_full_name = current_state_full.unwrap();
                    let parts: Vec<&str> = if let Value::String(ref s) = state_full_name {
                        s.split("::").collect()
                    } else {
                        vec![]
                    };

                    if parts.len() == 2 {
                        let binding_opt = {
                            let bp = self.blueprint.read().unwrap();
                            bp.states
                                .get(parts[0])
                                .and_then(|s| s.items.get(parts[1]))
                                .and_then(|i| i.bindings.get(event_name).cloned())
                        };

                        if let Some(binding) = binding_opt {
                            let mut method_locals = HashMap::new();
                            for (i, (_, arg_name)) in binding.args.iter().enumerate() {
                                if i < event_args.len() {
                                    method_locals.insert(arg_name.clone(), event_args[i].clone());
                                }
                            }
                            if self.is_trace_basic_enabled() {
                                self.add_trace(
                                    "STATE_EVENT",
                                    &format!(
                                        "{}.sendCode({}) -> {:?}",
                                        receiver, event_name, state_full_name
                                    ),
                                    &format!(
                                        "{:?}",
                                        event_args
                                            .iter()
                                            .map(Self::value_label)
                                            .collect::<Vec<_>>()
                                    ),
                                );
                            }

                            match self.execute_statements(
                                new_env,
                                &binding.statements,
                                &mut method_locals,
                            ) {
                                ExecResult::Return(v) | ExecResult::Normal(v) => return Ok(v),
                                ExecResult::Throw(e) => return Err(e),
                            }
                        }
                    }
                }
                return Ok(Value::Null);
            } else {
                return Err(Value::String(
                    "send() requires event name as first argument".into(),
                ));
            }
        }

        if self.is_trace_basic_enabled() {
            self.add_trace(
                "CALL",
                &format!("{}.{}", receiver, method_name),
                &format!(
                    "{:?}",
                    eval_args.iter().map(Self::value_label).collect::<Vec<_>>()
                ),
            );
            self.add_trace(
                "RECEIVER",
                &format!("{}.{}", receiver, method_name),
                &target_entity_name,
            );
        }

        let method_opt = self
            .blueprint
            .read()
            .unwrap()
            .classes
            .get(cls_name)
            .and_then(|c| c.methods.get(method_name).cloned());

        if let Some(method) = method_opt {
            if !is_this_access && method.visibility == Visibility::Private {
                return Err(Value::String(format!(
                    "Method '{}' is private and cannot be called from outside",
                    method_name
                )));
            }

            let mut method_locals = HashMap::new();
            for (i, (_, arg_name)) in method.args.iter().enumerate() {
                if i < eval_args.len() {
                    let value = eval_args[i].clone();
                    self.trace_arg_bind(arg_name, &value);
                    method_locals.insert(arg_name.clone(), value);
                }
            }

            match self.execute_statements(new_env, &method.statements, &mut method_locals) {
                ExecResult::Return(v) | ExecResult::Normal(v) => {
                    if self.is_trace_basic_enabled() {
                        self.add_trace(
                            "RETURN",
                            &format!("{}.{}", receiver, method_name),
                            &Self::value_label(&v),
                        );
                    }
                    Ok(v)
                }
                ExecResult::Throw(e) => {
                    if self.is_trace_basic_enabled() {
                        self.add_trace(
                            "THROW",
                            &format!("{}.{}", receiver, method_name),
                            &Self::value_label(&e),
                        );
                    }
                    Err(e)
                }
            }
        } else {
            Err(Value::String(format!(
                "Method '{}' NOT FOUND in class '{}'",
                method_name, cls_name
            )))
        }
    }
}
