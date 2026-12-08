// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-tool-call — pluggable tool registry and dispatcher.
//!
//! Components register [`Tool`] implementations; callers invoke them by
//! name with a string argument payload. Includes a small set of real
//! built-in tools (echo, env, time, uuid) for immediate use.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// A callable tool.
pub trait Tool: Send + Sync {
    /// Unique tool name.
    fn name(&self) -> &str;
    /// Human-readable description.
    fn description(&self) -> &str;
    /// Parameter summary (free-form, e.g. "args...", "key=value...").
    fn parameters(&self) -> &str;
    /// Invoke the tool.
    fn call(&self, args: &str) -> Result<String, ToolError>;
}

/// Tool invocation errors.
#[derive(Debug)]
pub enum ToolError {
    /// Unknown tool name.
    UnknownTool(String),
    /// Tool rejected the arguments.
    InvalidArgs(String),
    /// Tool execution failed.
    Execution(String),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool(n) => write!(f, "unknown tool: {n}"),
            Self::InvalidArgs(m) => write!(f, "invalid args: {m}"),
            Self::Execution(m) => write!(f, "execution error: {m}"),
        }
    }
}

impl std::error::Error for ToolError {}

/// Registry of named tools with call accounting.
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
    calls: AtomicU64,
    errors: AtomicU64,
}

impl ToolRegistry {
    /// Empty registry.
    pub fn new() -> Self {
        Self {
            tools: BTreeMap::new(),
            calls: AtomicU64::new(0),
            errors: AtomicU64::new(0),
        }
    }

    /// Registry pre-populated with the built-in tools.
    pub fn with_builtins() -> Self {
        let mut r = Self::new();
        r.register(Arc::new(EchoTool));
        r.register(Arc::new(EnvTool));
        r.register(Arc::new(TimeTool));
        r.register(Arc::new(UuidTool));
        r
    }

    /// Register a tool; returns false if the name was already taken.
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> bool {
        self.tools.insert(tool.name().to_string(), tool).is_none()
    }

    /// Whether a tool is registered.
    pub fn contains(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    /// All registered tool names, sorted.
    pub fn names(&self) -> Vec<&str> {
        self.tools.keys().map(String::as_str).collect()
    }

    /// Tool metadata listing.
    pub fn list(&self) -> Vec<(&str, &str, &str)> {
        self.tools
            .values()
            .map(|t| (t.name(), t.description(), t.parameters()))
            .collect()
    }

    /// Invoke a tool by name.
    pub fn call(&self, name: &str, args: &str) -> Result<String, ToolError> {
        let tool = match self.tools.get(name) {
            Some(t) => t,
            None => {
                self.errors.fetch_add(1, Ordering::Relaxed);
                return Err(ToolError::UnknownTool(name.to_string()));
            }
        };
        match tool.call(args) {
            Ok(out) => {
                self.calls.fetch_add(1, Ordering::Relaxed);
                Ok(out)
            }
            Err(e) => {
                self.errors.fetch_add(1, Ordering::Relaxed);
                Err(e)
            }
        }
    }

    /// Total successful calls.
    pub fn call_count(&self) -> u64 {
        self.calls.load(Ordering::Relaxed)
    }

    /// Total failed calls.
    pub fn error_count(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

struct EchoTool;
impl Tool for EchoTool {
    fn name(&self) -> &str {
        "echo"
    }
    fn description(&self) -> &str {
        "Echo arguments back"
    }
    fn parameters(&self) -> &str {
        "text..."
    }
    fn call(&self, args: &str) -> Result<String, ToolError> {
        Ok(args.to_string())
    }
}

struct EnvTool;
impl Tool for EnvTool {
    fn name(&self) -> &str {
        "env"
    }
    fn description(&self) -> &str {
        "Print environment variables (optionally filtered by prefix)"
    }
    fn parameters(&self) -> &str {
        "[PREFIX]"
    }
    fn call(&self, args: &str) -> Result<String, ToolError> {
        let prefix = args.trim();
        let mut out = String::new();
        let mut keys: Vec<_> = std::env::vars().collect();
        keys.sort();
        for (k, v) in keys {
            if prefix.is_empty() || k.starts_with(prefix) {
                out.push_str(&format!("{k}={v}\n"));
            }
        }
        Ok(out)
    }
}

struct TimeTool;
impl Tool for TimeTool {
    fn name(&self) -> &str {
        "time"
    }
    fn description(&self) -> &str {
        "Print current Unix time (seconds, optional sub-second precision arg ignored)"
    }
    fn parameters(&self) -> &str {
        ""
    }
    fn call(&self, _args: &str) -> Result<String, ToolError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(format!("{}.{:09}", now.as_secs(), now.subsec_nanos()))
    }
}

struct UuidTool;
impl Tool for UuidTool {
    fn name(&self) -> &str {
        "uuid"
    }
    fn description(&self) -> &str {
        "Generate a random UUIDv4"
    }
    fn parameters(&self) -> &str {
        ""
    }
    fn call(&self, _args: &str) -> Result<String, ToolError> {
        let mut b = [0u8; 16];
        getrandom_like(&mut b);
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        Ok(format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
            b[14], b[15]
        ))
    }
}

fn getrandom_like(buf: &mut [u8]) {
    use std::time::{SystemTime, UNIX_EPOCH};
    // Fallback entropy: time + address + counter hashed through a simple PRNG.
    // Adequate for non-cryptographic IDs; documented limitation.
    static CTR: AtomicU64 = AtomicU64::new(0);
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (buf.as_ptr() as usize as u64)
        ^ CTR.fetch_add(0x9E3779B97F4A7C15, Ordering::Relaxed);
    let mut x = seed | 1;
    for chunk in buf.chunks_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let bytes = x.to_le_bytes();
        let n = chunk.len().min(8);
        chunk[..n].copy_from_slice(&bytes[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrange_act_assert_registry_dispatch() {
        let r = ToolRegistry::with_builtins();
        assert!(r.contains("echo"));
        assert_eq!(r.call("echo", "hello").unwrap(), "hello");
        assert!(matches!(
            r.call("nope", "x"),
            Err(ToolError::UnknownTool(_))
        ));
        assert_eq!(r.call_count(), 1);
        assert_eq!(r.error_count(), 1);
    }

    #[test]
    fn act_builtin_tools_real_output() {
        let r = ToolRegistry::with_builtins();
        let t = r.call("time", "").unwrap();
        assert!(t.contains('.'));
        let u = r.call("uuid", "").unwrap();
        assert_eq!(u.len(), 36);
        assert_eq!(u.chars().nth(14), Some('4'));
        let e = r.call("env", "PATH").unwrap();
        assert!(e.starts_with("PATH="));
    }

    #[test]
    fn act_custom_tool_registration() {
        struct Square;
        impl Tool for Square {
            fn name(&self) -> &str {
                "square"
            }
            fn description(&self) -> &str {
                "square a number"
            }
            fn parameters(&self) -> &str {
                "n"
            }
            fn call(&self, args: &str) -> Result<String, ToolError> {
                let n: i64 = args
                    .trim()
                    .parse()
                    .map_err(|_| ToolError::InvalidArgs(args.into()))?;
                Ok((n * n).to_string())
            }
        }
        let mut r = ToolRegistry::new();
        assert!(r.register(Arc::new(Square)));
        assert!(!r.register(Arc::new(Square))); // duplicate rejected
        assert_eq!(r.call("square", "7").unwrap(), "49");
    }
}
