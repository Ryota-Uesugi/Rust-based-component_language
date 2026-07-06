use super::{HotRuntime, Value};
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceMode {
    Off = 0,
    Basic = 1,
    Verbose = 2,
}

impl TraceMode {
    pub(crate) fn from_u8(value: u8) -> Self {
        match value {
            0 => TraceMode::Off,
            1 => TraceMode::Basic,
            2 => TraceMode::Verbose,
            _ => TraceMode::Basic,
        }
    }
}

impl HotRuntime {
    pub fn set_trace_mode(&self, mode: TraceMode) {
        self.trace_mode.store(mode as u8, Ordering::Relaxed);
    }

    pub fn get_trace_mode(&self) -> TraceMode {
        TraceMode::from_u8(self.trace_mode.load(Ordering::Relaxed))
    }

    pub(crate) fn is_trace_basic_enabled(&self) -> bool {
        self.trace_mode.load(Ordering::Relaxed) >= TraceMode::Basic as u8
    }

    pub(crate) fn is_trace_verbose_enabled(&self) -> bool {
        self.trace_mode.load(Ordering::Relaxed) >= TraceMode::Verbose as u8
    }

    pub(crate) fn escape_json(s: &str) -> String {
        s.replace("\\", "\\\\")
            .replace("\"", "\\\"")
            .replace("\n", "\\n")
            .replace("\r", "\\r")
            .replace("\t", "\\t")
    }

    pub(crate) fn add_trace(&self, action: &str, target: &str, value: &str) {
        if !self.is_trace_basic_enabled() {
            return;
        }
        let json_str = format!(
            "{{\"action\": \"{}\", \"target\": \"{}\", \"value\": \"{}\"}}",
            Self::escape_json(action),
            Self::escape_json(target),
            Self::escape_json(value)
        );
        let _ = self.trace_sender.send(json_str);
        if action != "NEW" && action != "ATTACH_COMPONENT" && action != "DETACH_COMPONENT" {
            self.apply_delay();
        }
    }

    pub(crate) fn instance_label(class_name: &str, instance_id: u64) -> String {
        format!("{}#{}", class_name, instance_id)
    }

    pub(crate) fn value_label(value: &Value) -> String {
        match value {
            Value::Int(i) => format!("Int({})", i),
            Value::Float(f) => format!("Float({})", f),
            Value::String(s) => format!("String({:?})", s),
            Value::Bool(b) => format!("Bool({})", b),
            Value::Null => "Null".to_string(),
            Value::Array(a) => format!("Array(len={})", a.read().unwrap().len()),
            Value::Dict(d) => format!("Dict(size={})", d.read().unwrap().len()), // 📌 追加
            Value::Instance(class_name, instance_id, _) => {
                format!(
                    "Instance({})",
                    Self::instance_label(class_name, *instance_id)
                )
            }
        }
    }

    pub(crate) fn trace_var_read(&self, scope: &str, name: &str, value: &Value) {
        if !self.is_trace_verbose_enabled() {
            return;
        }
        self.add_trace(
            &format!("READ_{}", scope.to_uppercase()),
            &format!("{}:{}", scope, name),
            &Self::value_label(value),
        );
    }

    pub(crate) fn trace_var_write(&self, scope: &str, name: &str, value: &Value) {
        if !self.is_trace_verbose_enabled() {
            return;
        }
        self.add_trace(
            &format!("SET_{}", scope.to_uppercase()),
            &format!("{}:{}", scope, name),
            &Self::value_label(value),
        );
    }

    pub(crate) fn trace_arg_bind(&self, name: &str, value: &Value) {
        if !self.is_trace_verbose_enabled() {
            return;
        }
        self.add_trace(
            "BIND_ARG",
            &format!("arg:{}", name),
            &Self::value_label(value),
        );
    }

    pub(crate) fn trace_this_read(&self, class_name: &str, instance_id: u64, value: &Value) {
        if !self.is_trace_verbose_enabled() {
            return;
        }
        self.add_trace(
            "READ_THIS",
            &format!("this:{}", Self::instance_label(class_name, instance_id)),
            &Self::value_label(value),
        );
    }

    pub(crate) fn apply_delay(&self) {
        let ms = *self.speed_ms.read().unwrap();
        if ms > 0 {
            use std::io::Write;
            std::io::stdout().flush().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
}