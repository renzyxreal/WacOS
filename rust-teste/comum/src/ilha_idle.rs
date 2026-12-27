//! Configuração do layout de 3 espaços (esquerda, centro, direita) da Ilha Dinâmica ociosa (`ilha_idle_layout`).
use crate::tr_pick;

pub const CHAVE_LAYOUT: &str = "ilha_idle_layout";
pub const CHAVE_SLOTS: &str = "ilha_idle_slots";
pub const CHAVE_AGUA_DATA: &str = "ilha_agua_data";
pub const CHAVE_AGUA_CNT: &str = "ilha_agua_cnt";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdleMod {
    Battery,
    Clock,
    Date,
    Cpu,
    Ram,
    Tasks,
    Water,
    Empty,
}

pub const MODS: [IdleMod; 8] = [
    IdleMod::Battery,
    IdleMod::Clock,
    IdleMod::Date,
    IdleMod::Cpu,
    IdleMod::Ram,
    IdleMod::Tasks,
    IdleMod::Water,
    IdleMod::Empty,
];

pub const PADRAO: [IdleMod; 3] = [IdleMod::Battery, IdleMod::Clock, IdleMod::Empty];

impl IdleMod {
    pub fn id(self) -> &'static str {
        match self {
            IdleMod::Battery => "battery",
            IdleMod::Clock => "clock",
            IdleMod::Date => "date",
            IdleMod::Cpu => "cpu",
            IdleMod::Ram => "ram",
            IdleMod::Tasks => "tasks",
            IdleMod::Water => "water",
            IdleMod::Empty => "empty",
        }
    }
    pub fn from_id(s: &str) -> IdleMod {
        MODS.iter().copied().find(|m| m.id() == s.trim()).unwrap_or(IdleMod::Empty)
    }
    pub fn nome(self) -> String {
        match self {
            IdleMod::Battery => tr_pick("Bateria", "Battery"),
            IdleMod::Clock => tr_pick("Relógio", "Clock"),
            IdleMod::Date => tr_pick("Data", "Date"),
            IdleMod::Cpu => tr_pick("CPU", "CPU"),
            IdleMod::Ram => tr_pick("RAM", "RAM"),
            IdleMod::Tasks => tr_pick("Tarefas", "Tasks"),
            IdleMod::Water => tr_pick("Água", "Water"),
            IdleMod::Empty => tr_pick("Vazio", "Empty"),
        }
    }
    pub fn rgb(self) -> u32 {
        match self {
            IdleMod::Battery => 0x34C759,
            IdleMod::Clock => 0xA594F9,
            IdleMod::Date => 0x64A8FF,
            IdleMod::Cpu => 0x9E8CFC,
            IdleMod::Ram => 0xD68DF0,
            IdleMod::Tasks => 0xF5B041,
            IdleMod::Water => 0x46C8E8,
            IdleMod::Empty => 0x8E8E93,
        }
    }
}

pub fn ler(s: &str) -> [IdleMod; 3] {
    if s.trim().is_empty() {
        return PADRAO;
    }
    let mut out = PADRAO;
    for (i, p) in s.split(',').take(3).enumerate() {
        out[i] = IdleMod::from_id(p);
    }
    out
}

pub fn gravar(slots: [IdleMod; 3]) -> String {
    format!("{},{},{}", slots[0].id(), slots[1].id(), slots[2].id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_default() {
        assert_eq!(ler(""), PADRAO);
        let s = [IdleMod::Water, IdleMod::Date, IdleMod::Tasks];
        assert_eq!(ler(&gravar(s)), s);
        assert_eq!(ler("ram,invalid,cpu"), [IdleMod::Ram, IdleMod::Empty, IdleMod::Cpu]);
    }
}
