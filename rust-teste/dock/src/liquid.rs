//! Tema atual: Liquid Glass (Tahoe/Golden Gate), Leopard ou System 1.
#![allow(dead_code)]

pub fn on() -> bool {
    crate::backdrop::current().liquid
}
pub fn golden() -> bool {
    crate::backdrop::current().golden
}
pub fn leopard() -> bool {
    crate::backdrop::current().leopard
}
pub fn system1() -> bool {
    crate::backdrop::current().system1
}
pub fn system1_ajuste() -> bool {
    crate::shell::setting("liquid_glass", "0") != "1" && crate::shell::setting("system1", "0") == "1"
}
