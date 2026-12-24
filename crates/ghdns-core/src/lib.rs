//! ghdns 核心库：DNS 测试、端口延迟、hosts 区块、系统 DNS、配置读写。
//! 纯库，不依赖 tauri，可单独测试。

pub mod config;
pub mod dns;
pub mod hosts;
pub mod model;
pub mod ports;
pub mod round;
pub mod sysdns;
