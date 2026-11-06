//! Модули парсинга ссылок различных протоколов.

mod hysteria2;
mod masque;
mod tuic;
mod vless;

pub use hysteria2::parse_hysteria2_uri;
pub use masque::parse_masque_uri;
pub use tuic::parse_tuic_uri;
pub use vless::parse_vless_uri;
