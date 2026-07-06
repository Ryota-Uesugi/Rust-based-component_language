use crate::runtime::{HotRuntime, TraceMode, Value};
use crate::script_loader::load_blueprint_from_scripts;
use std::io::{self, Write};
use std::sync::atomic::Ordering;

fn escape_json_string(s: &str) -> String {
    s.replace("\\", "\\\\")
        .replace("\"", "\\\"")
        .replace("\n", "\\n")
        .replace("\r", "\\r")
        .replace("\t", "\\t")
}

fn print_error_json(msg: &str) {
    println!(
        r#"{{"status": "error", "message": "{}"}}"#,
        escape_json_string(msg)
    );
}

fn print_success_json(msg: &str) {
    println!(
        r#"{{"status": "success", "message": "{}"}}"#,
        escape_json_string(msg)
    );
}

fn parse_cli_value(s: &str) -> Value {
    if s == "null" {
        Value::Null
    } else if s == "true" {
        Value::Bool(true)
    } else if s == "false" {
        Value::Bool(false)
    } else if let Ok(num) = s.parse::<i32>() {
        Value::Int(num)
    } else if let Ok(fnum) = s.parse::<f32>() {
        Value::Float(fnum)
    } else {
        Value::String(s.to_string())
    }
}

fn instance_label(class_name: &str, instance_id: u64) -> String {
    format!("{}#{}", class_name, instance_id)
}

fn value_to_display_string(v: &Value) -> String {
    match v {
        Value::Int(i) => format!("{}", i),
        Value::Float(f) => format!("{}", f),
        Value::String(s) => format!("\"{}\"", s),
        Value::Bool(b) => format!("{}", b),
        Value::Null => "null".to_string(),
        Value::Array(a) => format!("[Array length={}]", a.read().unwrap().len()),
        Value::Dict(d) => format!("[Dict size={}]", d.read().unwrap().len()), // 📌 追加
        Value::Instance(name, id, _) => format!("[Instance {}]", instance_label(name, *id)),
    }
}

fn value_to_json_string(v: &Value) -> String {
    match v {
        Value::Int(i) => format!("{}", i),
        Value::Float(f) => format!("{}", f),
        Value::String(s) => format!("\"{}\"", escape_json_string(s)),
        Value::Bool(b) => format!("{}", b),
        Value::Null => "null".to_string(),
        Value::Array(a) => format!("\"[Array length={}]\"", a.read().unwrap().len()),
        Value::Dict(d) => format!("\"[Dict size={}]\"", d.read().unwrap().len()), // 📌 追加
        Value::Instance(name, id, _) => format!(
            "\"[Instance {}]\"",
            escape_json_string(&instance_label(name, *id))
        ),
    }
}

fn print_help(is_json: bool) {
    if is_json {
        println!(r#"{{"status": "success", "message": "help information omitted for JSON"}}"#);
        return;
    }
    println!("📘 --- Boxy Engine CLI Help ---");
    println!("基本:");
    println!("  help / list / entities");
    println!("  create <Entity名> [親Entity名]");
    println!("  destroy <Entity名>");
    println!("  components <Entity名>");
    println!("情報検索:");
    println!(
        "  query <Class名>        - 指定クラスのPublic関数、変数、State、依存関係を確認"
    );
    println!("  search <キーワード>    - 組み込みのネイティブ関数を検索");
    println!("スクリプト読み込み:");
    println!("  scriptdir [ディレクトリ]");
    println!("  reload [ディレクトリ] [--keep-entities]");
    println!("Component操作:");
    println!("  attach <Entity名> <Class名>");
    println!("  detach <Entity名> <Class名>");
    println!("  inspect <Entity名>");
    println!("State確認:");
    println!("  state <Entity名> <Component名>");
    println!("Field操作:");
    println!("  get <Entity名> <Component名> <field名>");
    println!("  set <Entity名> <Component名> <field名> <値>");
    println!("Method実行:");
    println!("  call <Entity名> <Component名> <Method名> [引数...]");
    println!("  callwait <Entity名> <Component名> <Method名> [引数...]");
    println!("タスク管理:");
    println!("  tasks");
    println!("  cancel <taskId | all>");
    println!("トレース:");
    println!("  trace [off|basic|verbose|status]");
    println!("その他:");
    println!("  speed <ミリ秒> / clear / export / exit");
    println!("-------------------------------");
}

fn print_loaded_blueprint(runtime: &HotRuntime, is_json: bool) {
    let bp = runtime.blueprint.read().unwrap();
    if is_json {
        let classes: Vec<String> = bp
            .classes
            .keys()
            .map(|k| format!("\"{}\"", escape_json_string(k)))
            .collect();
        let deps: Vec<String> = bp
            .dependencies
            .keys()
            .map(|k| format!("\"{}\"", escape_json_string(k)))
            .collect();
        println!(
            r#"{{"status": "success", "classes": [{}], "dependencies": [{}]}}"#,
            classes.join(", "),
            deps.join(", ")
        );
        return;
    }
    println!("📦 --- Loaded Blueprint ---");
    for (name, cls) in &bp.classes {
        println!("class {} {{", name);
        
        if let Some(dep) = bp.dependencies.get(name) {
            if !dep.requires.is_empty() {
                println!("    requires {};", dep.requires.join(", "));
            }
            if !dep.require_parents.is_empty() {
                println!("    require_parents {};", dep.require_parents.join(", "));
            }
            if !dep.require_children.is_empty() {
                println!("    require_children {};", dep.require_children.join(", "));
            }
        }

        for f in cls.fields.keys() {
            println!("    field {};", f);
        }
        for (m_name, m_decl) in &cls.methods {
            let arg_names: Vec<String> = m_decl.args.iter().map(|(_, n)| n.clone()).collect();
            println!("    fn {}({});", m_name, arg_names.join(", "));
        }
        println!("}}");
    }
    println!("--------------------------");
}

fn print_entities(runtime: &HotRuntime, is_json: bool) {
    let ents = runtime.entities.read().unwrap();
    if is_json {
        let ents_json: Vec<String> = ents
            .iter()
            .map(|(name, e)| {
                let p_str = e.parent_name.clone().unwrap_or_else(|| "Root".into());
                format!(
                    r#"{{"name": "{}", "parent": "{}", "components_count": {}}}"#,
                    escape_json_string(name),
                    escape_json_string(&p_str),
                    e.components.len()
                )
            })
            .collect();
        println!(
            r#"{{"status": "success", "entities": [{}]}}"#,
            ents_json.join(", ")
        );
        return;
    }
    println!("🌍 --- Entities ---");
    for (entity_name, entity) in ents.iter() {
        let p_str = entity.parent_name.clone().unwrap_or_else(|| "Root".into());
        println!(
            "  {} (Parent: {})  -  {} component(s)",
            entity_name,
            p_str,
            entity.components.len()
        );
    }
    println!("------------------");
}

fn print_components(runtime: &HotRuntime, entity_name: &str, is_json: bool) {
    let ents = runtime.entities.read().unwrap();
    if let Some(entity) = ents.get(entity_name) {
        if is_json {
            let mut comps = vec![];
            for (c_name, value) in &entity.components {
                if let Value::Instance(class_name, id, _) = value {
                    comps.push(format!(
                        r#"{{"name": "{}", "is_instance": true, "class": "{}", "id": {}}}"#,
                        escape_json_string(c_name),
                        escape_json_string(class_name),
                        id
                    ));
                } else {
                    comps.push(format!(
                        r#"{{"name": "{}", "is_instance": false}}"#,
                        escape_json_string(c_name)
                    ));
                }
            }
            println!(
                r#"{{"status": "success", "entity": "{}", "components": [{}]}}"#,
                escape_json_string(entity_name),
                comps.join(", ")
            );
        } else {
            println!("🧩 --- Components of '{}' ---", entity_name);
            for (c_name, value) in &entity.components {
                match value {
                    Value::Instance(class_name, id, _) => {
                        println!("  {} -> {}", c_name, instance_label(class_name, *id))
                    }
                    _ => println!("  {} -> <non-instance>", c_name),
                }
            }
            println!("-----------------------------");
        }
    } else {
        if is_json {
            print_error_json("Entity not found");
        } else {
            println!("⚠️ Entity '{}' は存在しません。", entity_name);
        }
    }
}

fn inspect_component_state(
    runtime: &HotRuntime,
    entity_name: &str,
    component_name: &str,
    is_json: bool,
) {
    let ents = runtime.entities.read().unwrap();
    let entity = match ents.get(entity_name) {
        Some(e) => e,
        None => {
            if is_json {
                print_error_json("Entity not found");
            } else {
                println!("⚠️ Entity '{}' は存在しません。", entity_name);
            }
            return;
        }
    };
    let component = match entity.components.get(component_name) {
        Some(c) => c.clone(),
        None => {
            if is_json {
                print_error_json("Component not found");
            } else {
                println!("⚠️ Component '{}' はありません。", component_name);
            }
            return;
        }
    };
    drop(ents);

    if let Value::Instance(cls_name, _id, ctx) = component {
        let state_val = ctx.read().unwrap().get("__state").cloned();

        let state_str_val = if let Some(Value::String(ref st)) = state_val {
            Some(st.clone())
        } else {
            None
        };

        let mut current_sm = None;
        let mut current_item = None;

        if let Some(ref st) = state_str_val {
            let parts: Vec<&str> = st.split("::").collect();
            if parts.len() == 2 {
                current_sm = Some(parts[0].to_string());
                current_item = Some(parts[1].to_string());
            }
        }

        let bp = runtime.blueprint.read().unwrap();

        let mut sm_names_to_show: Vec<String> = if let Some(ref sm) = current_sm {
            vec![sm.clone()]
        } else {
            bp.states
                .keys()
                .filter(|s| s.starts_with(cls_name.as_str()) || cls_name.starts_with(s.as_str()))
                .cloned()
                .collect()
        };
        sm_names_to_show.sort();

        if is_json {
            let mut state_machines_json = Vec::new();

            for sm_name in &sm_names_to_show {
                if let Some(state_decl) = bp.states.get(sm_name) {
                    let mut items_json = Vec::new();
                    let mut item_names: Vec<&String> = state_decl.items.keys().collect();
                    item_names.sort();

                    for item_name in item_names {
                        let item_decl = &state_decl.items[item_name];
                        let is_current = current_item.as_ref() == Some(item_name);

                        let allowed_transitions = match &item_decl.allowed_transitions {
                            Some(trans) => {
                                let trans_strs: Vec<String> = trans
                                    .iter()
                                    .map(|t| format!("\"{}\"", escape_json_string(t)))
                                    .collect();
                                format!("[{}]", trans_strs.join(", "))
                            }
                            None => "null".to_string(),
                        };

                        let mut events_json = Vec::new();
                        let mut event_names: Vec<&String> = item_decl.bindings.keys().collect();
                        event_names.sort();
                        for event_name in event_names {
                            events_json.push(format!("\"{}\"", escape_json_string(event_name)));
                        }

                        items_json.push(format!(
                            r#"{{"name": "{}", "is_current": {}, "allowed_transitions": {}, "events": [{}]}}"#,
                            escape_json_string(item_name),
                            is_current,
                            allowed_transitions,
                            events_json.join(", ")
                        ));
                    }
                    state_machines_json.push(format!(
                        r#""{}": [{}]"#,
                        escape_json_string(sm_name),
                        items_json.join(", ")
                    ));
                }
            }

            let state_out = match &state_str_val {
                Some(st) => format!("\"{}\"", escape_json_string(st)),
                None => "null".to_string(),
            };

            println!(
                r#"{{"status": "success", "entity": "{}", "component": "{}", "state": {}, "state_machines": {{{}}}}}"#,
                escape_json_string(entity_name),
                escape_json_string(component_name),
                state_out,
                state_machines_json.join(", ")
            );
            return;
        }

        println!("📊 --- State Info: {}.{} ---", entity_name, component_name);

        if let Some(st) = state_str_val {
            println!("📍 現在のステート: {}", st);
        } else {
            println!("📍 現在のステート: (未設定)");
        }

        if sm_names_to_show.is_empty() {
            println!("⚠️ 関連するステートマシン定義が見つかりません。");
        } else {
            for sm_name in sm_names_to_show {
                if let Some(state_decl) = bp.states.get(&sm_name) {
                    println!("\n⚙️  [State Machine: {}]", sm_name);

                    let mut item_names: Vec<&String> = state_decl.items.keys().collect();
                    item_names.sort();

                    for item_name in item_names {
                        let item_decl = &state_decl.items[item_name];
                        let is_current = current_item.as_ref() == Some(item_name);

                        let mark = if is_current { "=>" } else { "  " };
                        let current_label = if is_current { "  <-- CURRENT" } else { "" };

                        println!(" {} {}{}", mark, item_name, current_label);

                        if !item_decl.bindings.is_empty() {
                            let mut event_names: Vec<&String> = item_decl.bindings.keys().collect();
                            event_names.sort();
                            for event_name in event_names {
                                let binding = &item_decl.bindings[event_name];
                                let arg_names: Vec<String> =
                                    binding.args.iter().map(|(_, n)| n.clone()).collect();
                                println!("      - event: {}({})", event_name, arg_names.join(", "));
                            }
                        }
                    }
                }
            }
        }
        println!("-----------------------------------");
    } else {
        if is_json {
            print_error_json("Component is not an instance");
        } else {
            println!(
                "⚠️ Component '{}' はインスタンスではありません。",
                component_name
            );
        }
    }
}

fn get_component_field(
    runtime: &HotRuntime,
    entity_name: &str,
    component_name: &str,
    field_name: &str,
    is_json: bool,
) {
    let component = {
        let ents = runtime.entities.read().unwrap();
        let entity = match ents.get(entity_name) {
            Some(e) => e,
            None => {
                if is_json {
                    print_error_json("Entity not found");
                } else {
                    println!("⚠️ Entity '{}' は存在しません。", entity_name);
                }
                return;
            }
        };
        match entity.components.get(component_name) {
            Some(c) => c.clone(),
            None => {
                if is_json {
                    print_error_json("Component not found");
                } else {
                    println!("⚠️ Component '{}' はありません。", component_name);
                }
                return;
            }
        }
    };
    if let Value::Instance(_, _, ctx) = component {
        let ctx_read = ctx.read().unwrap();
        if let Some(value) = ctx_read.get(field_name) {
            if is_json {
                println!(
                    r#"{{"status": "success", "field": "{}", "value": {}}}"#,
                    escape_json_string(field_name),
                    value_to_json_string(value)
                );
            } else {
                println!(
                    "🔎 {}.{}.{} = {}",
                    entity_name,
                    component_name,
                    field_name,
                    value_to_display_string(value)
                );
            }
        } else {
            if is_json {
                print_error_json("Field not found");
            } else {
                println!("⚠️ Field '{}' は存在しません。", field_name);
            }
        }
    } else {
        if is_json {
            print_error_json("Component is not an instance");
        } else {
            println!(
                "⚠️ Component '{}' はインスタンスではありません。",
                component_name
            );
        }
    }
}

fn set_component_field(
    runtime: &HotRuntime,
    entity_name: &str,
    component_name: &str,
    field_name: &str,
    value: Value,
    is_json: bool,
) {
    if field_name == "__class" || field_name == "__id" {
        if is_json {
            print_error_json(&format!("{} cannot be modified", field_name));
        } else {
            println!("⚠️ {} は変更できません。", field_name);
        }
        return;
    }
    let component = {
        let ents = runtime.entities.read().unwrap();
        let entity = match ents.get(entity_name) {
            Some(e) => e,
            None => {
                if is_json {
                    print_error_json("Entity not found");
                } else {
                    println!("⚠️ Entity '{}' は存在しません。", entity_name);
                }
                return;
            }
        };
        match entity.components.get(component_name) {
            Some(c) => c.clone(),
            None => {
                if is_json {
                    print_error_json("Component not found");
                } else {
                    println!("⚠️ Component '{}' はありません。", component_name);
                }
                return;
            }
        }
    };
    if let Value::Instance(_, _, ctx) = component {
        let mut ctx_write = ctx.write().unwrap();
        if !ctx_write.contains_key(field_name) {
            if is_json {
                print_error_json("Field not found");
            } else {
                println!("⚠️ Field '{}' は存在しません。", field_name);
            }
            return;
        }
        ctx_write.insert(field_name.to_string(), value.clone());
        if is_json {
            println!(
                r#"{{"status": "success", "field": "{}", "value": {}}}"#,
                escape_json_string(field_name),
                value_to_json_string(&value)
            );
        } else {
            println!(
                "✅ {}.{}.{} = {} に設定しました。",
                entity_name,
                component_name,
                field_name,
                value_to_display_string(&value)
            );
        }
    }
}

fn create_entity(
    runtime: &HotRuntime,
    entity_name: &str,
    parent_name: Option<String>,
    is_json: bool,
) {
    match runtime.create_entity(entity_name, parent_name) {
        Ok(_) => {
            if is_json {
                print_success_json(&format!("Entity '{}' created", entity_name));
            } else {
                println!("✅ Entity '{}' を作成しました。", entity_name);
            }
        }
        Err(e) => {
            if is_json {
                print_error_json(&e);
            } else {
                println!("⚠️ {}", e);
            }
        }
    }
}

fn destroy_entity(runtime: &HotRuntime, entity_name: &str, is_json: bool) {
    let mut ents = runtime.entities.write().unwrap();
    if ents.remove(entity_name).is_some() {
        if is_json {
            print_success_json(&format!("Entity '{}' deleted", entity_name));
        } else {
            println!("🗑️ Entity '{}' を削除しました。", entity_name);
        }
    } else {
        if is_json {
            print_error_json("Entity not found");
        } else {
            println!("⚠️ Entity '{}' は存在しません。", entity_name);
        }
    }
}

fn call_component_method_background(args: &[&str], runtime: &HotRuntime, is_json: bool) {
    if args.len() < 4 {
        if is_json {
            print_error_json("Usage: call <Entity> <Component> <Method> [args...]");
        } else {
            println!("使い方: call <Entity名> <Component名> <Method名> [引数...]");
        }
        return;
    }
    let rt = runtime.clone();
    let (entity, class, method) = (
        args[1].to_string(),
        args[2].to_string(),
        args[3].to_string(),
    );
    let call_args: Vec<Value> = args[4..].iter().map(|a| parse_cli_value(a)).collect();

    let task_id = rt.task_counter.fetch_add(1, Ordering::SeqCst);
    let desc = format!("{}.{}()", class, method);

    {
        let task_info = crate::runtime::TaskInfo {
            id: task_id,
            description: desc.clone(),
            cancel_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        rt.active_tasks.write().unwrap().insert(task_id, task_info);
    }

    if is_json {
        println!(
            r#"{{"status": "success", "message": "Background execution started", "task_id": {}}}"#,
            task_id
        );
    } else {
        println!(
            "🔄 バックグラウンドで実行を開始しました (Task {}): {}",
            task_id, desc
        );
    }

    std::thread::spawn(move || {
        let res = rt.execute_component_method(Some(task_id), &entity, &class, &method, call_args);

        rt.active_tasks.write().unwrap().remove(&task_id);

        if is_json {
            println!(
                r#"{{"event": "background_call_result", "task_id": {}, "class": "{}", "method": "{}", "result": "{:?}"}}"#,
                task_id,
                escape_json_string(&class),
                escape_json_string(&method),
                res
            );
        } else {
            println!("\n=> [Task {}] Result: {:?}", task_id, res);
            print!("> ");
            io::stdout().flush().unwrap();
        }
    });
}

fn call_component_method_wait(args: &[&str], runtime: &HotRuntime, is_json: bool) {
    if args.len() < 4 {
        if is_json {
            print_error_json("Usage: callwait <Entity> <Component> <Method> [args...]");
        } else {
            println!("使い方: callwait <Entity名> <Component名> <Method名> [引数...]");
        }
        return;
    }
    let call_args: Vec<Value> = args[4..].iter().map(|a| parse_cli_value(a)).collect();
    if !is_json {
        println!("▶️ 同期実行します: {}.{}()", args[2], args[3]);
    }
    let res = runtime.execute_component_method(None, args[1], args[2], args[3], call_args);
    if is_json {
        println!(r#"{{"status": "success", "result": "{:?}"}}"#, res);
    } else {
        println!("=> [{}.{}] Result: {:?}", args[2], args[3], res);
    }
}

fn query_class(runtime: &HotRuntime, class_name: &str, is_json: bool) {
    let bp = runtime.blueprint.read().unwrap();
    let cls = match bp.classes.get(class_name) {
        Some(c) => c,
        None => {
            if is_json {
                print_error_json("Class not found");
            } else {
                println!("⚠️ クラス '{}' は見つかりません。", class_name);
            }
            return;
        }
    };

    let mut pub_methods = Vec::new();
    for (m_name, m_decl) in &cls.methods {
        if m_decl.visibility == crate::ast::Visibility::Public {
            let args_str: Vec<String> = m_decl.args.iter().map(|(_, n)| n.clone()).collect();
            pub_methods.push(format!("{}({})", m_name, args_str.join(", ")));
        }
    }
    pub_methods.sort();

    let mut fields: Vec<String> = cls.fields.keys().cloned().collect();
    fields.sort();

    let mut state_keywords = Vec::new();
    for (s_name, s_decl) in &bp.states {
        if s_name.starts_with(class_name) || class_name.starts_with(s_name.as_str()) {
            for (item_name, item) in &s_decl.items {
                for (event_name, binding) in &item.bindings {
                    let args_str: Vec<String> =
                        binding.args.iter().map(|(_, n)| n.clone()).collect();
                    state_keywords.push(format!(
                        "{}::{} -> {}({})",
                        s_name,
                        item_name,
                        event_name,
                        args_str.join(", ")
                    ));
                }
            }
        }
    }
    state_keywords.sort();

    if is_json {
        let methods_json: Vec<String> = pub_methods
            .iter()
            .map(|m| format!("\"{}\"", escape_json_string(m)))
            .collect();
        let fields_json: Vec<String> = fields
            .iter()
            .map(|f| format!("\"{}\"", escape_json_string(f)))
            .collect();
        let states_json: Vec<String> = state_keywords
            .iter()
            .map(|s| format!("\"{}\"", escape_json_string(s)))
            .collect();
        println!(
            r#"{{"status": "success", "class": "{}", "public_methods": [{}], "fields": [{}], "state_keywords": [{}]}}"#,
            escape_json_string(class_name),
            methods_json.join(", "),
            fields_json.join(", "),
            states_json.join(", ")
        );
    } else {
        println!("🔍 --- Query Result: {} ---", class_name);
        
        println!("[Dependencies]");
        if let Some(dep) = bp.dependencies.get(class_name) {
            if !dep.requires.is_empty() {
                println!("  - requires: {}", dep.requires.join(", "));
            }
            if !dep.require_parents.is_empty() {
                println!("  - require_parents: {}", dep.require_parents.join(", "));
            }
            if !dep.require_children.is_empty() {
                println!("  - require_children: {}", dep.require_children.join(", "));
            }
            if dep.requires.is_empty() && dep.require_parents.is_empty() && dep.require_children.is_empty() {
                 println!("  (None)");
            }
        } else {
            println!("  (None)");
        }

        println!("[Public Methods]");
        if pub_methods.is_empty() {
            println!("  (None)");
        } else {
            for m in &pub_methods {
                println!("  - {}", m);
            }
        }

        println!("[Fields]");
        if fields.is_empty() {
            println!("  (None)");
        } else {
            for f in &fields {
                println!("  - {}", f);
            }
        }

        println!("[State Keywords]");
        if state_keywords.is_empty() {
            println!("  (None)");
        } else {
            for s in &state_keywords {
                println!("  - {}", s);
            }
        }
        println!("----------------------------");
    }
}

fn search_keyword(_runtime: &HotRuntime, keyword: &str, is_json: bool) {
    let kw = keyword.to_lowercase();
    let mut matched_natives = Vec::new();

    for f in crate::runtime::native_functions::NATIVE_FUNCTIONS {
        if f.to_lowercase().contains(&kw) {
            matched_natives.push(f.to_string());
        }
    }

    if is_json {
        let natives_json: Vec<String> = matched_natives
            .iter()
            .map(|s| format!("\"{}\"", escape_json_string(s)))
            .collect();
        println!(
            r#"{{"status": "success", "keyword": "{}", "native_functions": [{}]}}"#,
            escape_json_string(keyword),
            natives_json.join(", ")
        );
    } else {
        println!(
            "🔎 --- Search Result (Native Functions Only): '{}' ---",
            keyword
        );
        if matched_natives.is_empty() {
            println!("  (No native functions matched)");
        } else {
            for n in &matched_natives {
                println!("  - {}", n);
            }
        }
        println!("-----------------------------------------------------");
    }
}

fn handle_trace_command(args: &[&str], runtime: &HotRuntime, is_json: bool) {
    if args.len() == 1 || args[1] == "status" {
        if is_json {
            println!(
                r#"{{"status": "success", "trace_mode": "{:?}"}}"#,
                runtime.get_trace_mode()
            );
        } else {
            println!("🚀 TraceMode: {:?}", runtime.get_trace_mode());
        }
        return;
    }
    match args[1] {
        "off" => {
            runtime.set_trace_mode(TraceMode::Off);
            if is_json {
                print_success_json("Trace off");
            }
        }
        "basic" => {
            runtime.set_trace_mode(TraceMode::Basic);
            if is_json {
                print_success_json("Trace basic");
            }
        }
        "verbose" => {
            runtime.set_trace_mode(TraceMode::Verbose);
            if is_json {
                print_success_json("Trace verbose");
            }
        }
        _ => {
            if is_json {
                print_error_json("Usage: trace [off|basic|verbose|status]");
            } else {
                println!("使い方: trace [off|basic|verbose|status]");
            }
        }
    }
}

fn handle_scriptdir_command(args: &[&str], scripts_dir: &mut String, is_json: bool) {
    if args.len() == 1 {
        if is_json {
            println!(
                r#"{{"status": "success", "directory": "{}"}}"#,
                escape_json_string(scripts_dir)
            );
        } else {
            println!("📁 現在のディレクトリ: {}", scripts_dir);
        }
    } else if args.len() == 2 {
        *scripts_dir = args[1].to_string();
        if is_json {
            print_success_json(&format!("Directory set to {}", scripts_dir));
        } else {
            println!("✅ ディレクトリを '{}' に設定しました。", scripts_dir);
        }
    } else {
        if is_json {
            print_error_json("Usage: scriptdir [dir]");
        } else {
            println!("使い方: scriptdir [ディレクトリ]");
        }
    }
}

fn handle_reload_command(
    args: &[&str],
    runtime: &HotRuntime,
    scripts_dir: &mut String,
    is_json: bool,
) {
    let mut next_dir: Option<String> = None;
    let mut keep_entities = false;
    match args.len() {
        1 => {}
        2 => {
            if args[1] == "--keep-entities" {
                keep_entities = true;
            } else {
                next_dir = Some(args[1].to_string());
            }
        }
        3 => {
            if args[2] == "--keep-entities" {
                next_dir = Some(args[1].to_string());
                keep_entities = true;
            } else {
                if is_json {
                    print_error_json("Invalid arguments");
                }
                return;
            }
        }
        _ => {
            if is_json {
                print_error_json("Invalid arguments");
            }
            return;
        }
    }
    if let Some(dir) = next_dir {
        *scripts_dir = dir;
    }
    let new_blueprint = load_blueprint_from_scripts(scripts_dir);
    *runtime.blueprint.write().unwrap() = new_blueprint;
    if !keep_entities {
        runtime.entities.write().unwrap().clear();
    }
    if is_json {
        print_success_json("Reload complete");
    } else {
        println!("✅ 再読み込み完了");
    }
}

fn export_runtime_state(runtime: &HotRuntime, is_json: bool) {
    let bp = runtime.blueprint.read().unwrap();
    let mut classes_json = Vec::new();
    for (c_name, cls) in &bp.classes {
        let fields_json: Vec<String> = cls
            .fields
            .keys()
            .map(|f| format!("\"{}\"", escape_json_string(f)))
            .collect();
        let methods_json: Vec<String> = cls
            .methods
            .iter()
            .map(|(m_name, m_decl)| {
                let args_json: Vec<String> = m_decl
                    .args
                    .iter()
                    .map(|(_, a)| format!("\"{}\"", escape_json_string(a)))
                    .collect();
                format!(
                    "{{\"name\": \"{}\", \"args\": [{}]}}",
                    escape_json_string(m_name),
                    args_json.join(", ")
                )
            })
            .collect();
        classes_json.push(format!(
            "\"{}\": {{\"name\": \"{}\", \"fields\": [{}], \"methods\": [{}]}}",
            escape_json_string(c_name),
            escape_json_string(c_name),
            fields_json.join(", "),
            methods_json.join(", ")
        ));
    }
    
    let mut deps_json = Vec::new();
    for (d_name, dep) in &bp.dependencies {
        let req_json: Vec<String> = dep.requires.iter().map(|s| format!("\"{}\"", escape_json_string(s))).collect();
        let p_req_json: Vec<String> = dep.require_parents.iter().map(|s| format!("\"{}\"", escape_json_string(s))).collect();
        let c_req_json: Vec<String> = dep.require_children.iter().map(|s| format!("\"{}\"", escape_json_string(s))).collect();
        deps_json.push(format!(
            "\"{}\": {{\"name\": \"{}\", \"requires\": [{}], \"require_parents\": [{}], \"require_children\": [{}]}}",
            escape_json_string(d_name),
            escape_json_string(d_name),
            req_json.join(", "),
            p_req_json.join(", "),
            c_req_json.join(", ")
        ));
    }

    let blueprint_json = format!(
        "{{\"classes\": {{{}}}, \"dependencies\": {{{}}}}}", 
        classes_json.join(", "), 
        deps_json.join(", ")
    );
    drop(bp);

    let ents = runtime.entities.read().unwrap();
    let mut json_entities = Vec::new();
    for (entity_name, entity) in ents.iter() {
        let mut components_json = Vec::new();
        for (c_name, inst) in &entity.components {
            if let Value::Instance(class_name, instance_id, ctx) = inst {
                let fields_json: Vec<String> = ctx
                    .read()
                    .unwrap()
                    .iter()
                    .filter(|(f, _)| *f != "__class" && *f != "__id")
                    .map(|(f, v)| {
                        format!("\"{}\": {}", escape_json_string(f), value_to_json_string(v))
                    })
                    .collect();
                components_json.push(format!(
                    "{{\"className\": \"{}\", \"instanceId\": {}, \"instanceLabel\": \"{}\", \"runtimeClassName\": \"{}\", \"fields\": {{{}}}}}",
                    escape_json_string(c_name),
                    instance_id,
                    escape_json_string(&instance_label(class_name, *instance_id)),
                    escape_json_string(class_name),
                    fields_json.join(", ")
                ));
            }
        }
        json_entities.push(format!(
            "\"{}\": {{\"id\": \"{}\", \"parentId\": {}, \"children\": [{}], \"components\": [{}]}}",
            escape_json_string(entity_name),
            escape_json_string(entity_name),
            entity.parent_name
                .as_ref()
                .map(|p| format!("\"{}\"", escape_json_string(p)))
                .unwrap_or_else(|| "null".into()),
            entity
                .children
                .iter()
                .map(|c| format!("\"{}\"", escape_json_string(c)))
                .collect::<Vec<_>>()
                .join(", "),
            components_json.join(", ")
        ));
    }

    let final_json = format!(
        "{{\"blueprint\": {}, \"entities\": {{{}}}}}",
        blueprint_json,
        json_entities.join(", ")
    );
    if is_json {
        println!("{}", final_json);
    } else {
        println!(
            "===JSON_EXPORT_START===\n{}\n===JSON_EXPORT_END===",
            final_json
        );
    }
}

fn handle_command(raw_args: &[&str], runtime: &HotRuntime, scripts_dir: &mut String) -> bool {
    let mut args_vec = Vec::new();
    let mut is_json = false;

    for arg in raw_args {
        if *arg == "-json" {
            is_json = true;
        } else {
            args_vec.push(*arg);
        }
    }

    if args_vec.is_empty() {
        return true;
    }
    let args = &args_vec[..];

    match args[0] {
        "help" => print_help(is_json),
        "list" => print_loaded_blueprint(runtime, is_json),
        "scriptdir" => handle_scriptdir_command(args, scripts_dir, is_json),
        "reload" => handle_reload_command(args, runtime, scripts_dir, is_json),
        "create" => {
            if args.len() == 2 {
                create_entity(runtime, args[1], None, is_json);
            } else if args.len() == 3 {
                create_entity(runtime, args[1], Some(args[2].to_string()), is_json);
            } else {
                if is_json {
                    print_error_json("Usage: create <Entity> [ParentEntity]");
                } else {
                    println!("使い方: create <Entity名> [親Entity名]");
                }
            }
        }
        "destroy" => {
            if args.len() == 2 {
                destroy_entity(runtime, args[1], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: destroy <Entity>");
                } else {
                    println!("使い方: destroy <Entity名>");
                }
            }
        }
        "entities" => print_entities(runtime, is_json),
        "components" => {
            if args.len() == 2 {
                print_components(runtime, args[1], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: components <Entity>");
                } else {
                    println!("使い方: components <Entity名>");
                }
            }
        }
        "attach" => {
            if args.len() == 3 {
                match runtime.attach_component(args[1], args[2]) {
                    Ok(_) => {
                        if is_json {
                            print_success_json("Component attached");
                        }
                    }
                    Err(e) => {
                        if is_json {
                            print_error_json(&e);
                        } else {
                            println!("⚠️ アタッチ失敗: {}", e);
                        }
                    }
                }
            } else {
                if is_json {
                    print_error_json("Usage: attach <Entity> <Class>");
                } else {
                    println!("使い方: attach <Entity名> <Class名>");
                }
            }
        }
        "detach" => {
            if args.len() == 3 {
                runtime.detach_component(args[1], args[2]);
                if is_json {
                    print_success_json("Component detached");
                }
            } else {
                if is_json {
                    print_error_json("Usage: detach <Entity> <Class>");
                } else {
                    println!("使い方: detach <Entity名> <Class名>");
                }
            }
        }
        "state" => {
            if args.len() == 3 {
                inspect_component_state(runtime, args[1], args[2], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: state <Entity> <Component>");
                } else {
                    println!("使い方: state <Entity名> <Component名>");
                }
            }
        }
        "call" => call_component_method_background(args, runtime, is_json),
        "callwait" => call_component_method_wait(args, runtime, is_json),
        "inspect" => {
            if args.len() == 2 {
                runtime.inspect_entity(args[1]);
                if is_json {
                    println!(
                        r#"{{"status": "success", "message": "Entity inspected internally"}}"#
                    );
                }
            } else {
                if is_json {
                    print_error_json("Usage: inspect <Entity>");
                } else {
                    println!("使い方: inspect <Entity名>");
                }
            }
        }
        "get" => {
            if args.len() == 4 {
                get_component_field(runtime, args[1], args[2], args[3], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: get <Entity> <Component> <field>");
                } else {
                    println!("使い方: get <Entity名> <Component名> <field名>");
                }
            }
        }
        "set" => {
            if args.len() == 5 {
                set_component_field(
                    runtime,
                    args[1],
                    args[2],
                    args[3],
                    parse_cli_value(args[4]),
                    is_json,
                );
            } else {
                if is_json {
                    print_error_json("Usage: set <Entity> <Component> <field> <value>");
                } else {
                    println!("使い方: set <Entity名> <Component名> <field名> <値>");
                }
            }
        }
        "query" => {
            if args.len() == 2 {
                query_class(runtime, args[1], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: query <ClassName>");
                } else {
                    println!("使い方: query <Class名>");
                }
            }
        }
        "search" => {
            if args.len() == 2 {
                search_keyword(runtime, args[1], is_json);
            } else {
                if is_json {
                    print_error_json("Usage: search <Keyword>");
                } else {
                    println!("使い方: search <キーワード>");
                }
            }
        }
        "tasks" => {
            let tasks = runtime.active_tasks.read().unwrap();
            if is_json {
                let mut json_tasks = Vec::new();
                for (id, t) in tasks.iter() {
                    json_tasks.push(format!(
                        r#"{{"id": {}, "description": "{}"}}"#,
                        id,
                        escape_json_string(&t.description)
                    ));
                }
                println!(
                    r#"{{"status": "success", "tasks": [{}]}}"#,
                    json_tasks.join(", ")
                );
            } else {
                println!("📋 --- Active Tasks ---");
                if tasks.is_empty() {
                    println!("  No active tasks.");
                } else {
                    for (id, t) in tasks.iter() {
                        println!("  [{}] {}", id, t.description);
                    }
                }
                println!("------------------------");
            }
        }
        "cancel" => {
            if args.len() == 2 {
                let id_str = args[1];
                let mut found = false;
                if id_str == "all" {
                    let tasks = runtime.active_tasks.read().unwrap();
                    for t in tasks.values() {
                        t.cancel_flag.store(true, Ordering::Relaxed);
                    }
                    found = true;
                } else if let Ok(tid) = id_str.parse::<u64>() {
                    let tasks = runtime.active_tasks.read().unwrap();
                    if let Some(t) = tasks.get(&tid) {
                        t.cancel_flag.store(true, Ordering::Relaxed);
                        found = true;
                    }
                }

                if found {
                    if is_json {
                        print_success_json("Cancellation requested");
                    } else {
                        println!("🛑 キャンセルをリクエストしました。");
                    }
                } else {
                    if is_json {
                        print_error_json("Task not found");
                    } else {
                        println!("⚠️ 指定されたタスクが見つかりません。");
                    }
                }
            } else {
                if is_json {
                    print_error_json("Usage: cancel <taskId | all>");
                } else {
                    println!("使い方: cancel <taskId | all>");
                }
            }
        }
        "trace" => handle_trace_command(args, runtime, is_json),
        "export" => export_runtime_state(runtime, is_json),
        "speed" => {
            if args.len() == 2 {
                if let Ok(ms) = args[1].parse::<u64>() {
                    *runtime.speed_ms.write().unwrap() = ms;
                    if is_json {
                        print_success_json(&format!("Speed set to {} ms", ms));
                    } else {
                        println!("✅ 実行速度(遅延)を {} ms に設定しました。", ms);
                    }
                } else {
                    if is_json {
                        print_error_json("Milliseconds must be integer >= 0");
                    } else {
                        println!("⚠️ ミリ秒には0以上の整数を指定してください。");
                    }
                }
            } else {
                if is_json {
                    print_error_json("Usage: speed <ms>");
                } else {
                    println!("使い方: speed <ミリ秒>");
                }
            }
        }
        "clear" => {
            runtime.entities.write().unwrap().clear();
            if is_json {
                print_success_json("Cleared");
            } else {
                println!("🧹 削除完了");
            }
        }
        "exit" => return false,
        _ => {
            if is_json {
                print_error_json("Unknown command");
            } else {
                println!("Unknown command. Type 'help'");
            }
        }
    }
    true
}

pub fn run_cli(runtime: HotRuntime, initial_scripts_dir: String) {
    let mut scripts_dir = initial_scripts_dir;
    println!("\n🎮 Boxy Engine CLI - Interactive Mode");
    loop {
        print!("> ");
        io::stdout().flush().unwrap();
        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            continue;
        }
        let args: Vec<&str> = input.split_whitespace().collect();
        if args.is_empty() {
            continue;
        }
        if !handle_command(&args, &runtime, &mut scripts_dir) {
            break;
        }
    }
}