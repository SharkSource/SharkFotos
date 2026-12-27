//! Datas no horário do computador. Os momentos são segundos desde 1970, em UTC.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
};

/// De 1601, onde o Windows começa a contar, até 1970.
const DIFERENCA: i64 = 11_644_473_600;
const POR_SEGUNDO: i64 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub ano: u16,
    pub mes: u16,
    pub dia: u16,
    pub hora: u16,
    pub minuto: u16,
}

pub fn do_filetime(f: FILETIME) -> i64 {
    let n = (i64::from(f.dwHighDateTime) << 32) | i64::from(f.dwLowDateTime);
    n / POR_SEGUNDO - DIFERENCA
}

pub fn local(momento: i64) -> Data {
    let f = para_filetime(momento);
    let (mut utc, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: as estruturas vivem durante as chamadas. O horário de verão é o da própria data.
    unsafe {
        _ = FileTimeToSystemTime(&f, &mut utc);
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut l).is_err() {
            l = utc;
        }
    }
    Data {
        ano: l.wYear,
        mes: l.wMonth,
        dia: l.wDay,
        hora: l.wHour,
        minuto: l.wMinute,
    }
}

/// O contrário de `local`. `None` em uma data que não existe.
pub fn do_local(d: Data) -> Option<i64> {
    let l = SYSTEMTIME {
        wYear: d.ano,
        wMonth: d.mes,
        wDay: d.dia,
        wHour: d.hora,
        wMinute: d.minuto,
        ..Default::default()
    };
    let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: as estruturas vivem durante as chamadas.
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &l, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut f).ok()?;
    }
    Some(do_filetime(f))
}

/// O dia de `novo`, contado desde 1601, com a hora de `antigo`.
pub fn com_o_dia(antigo: i64, novo: i64) -> Option<i64> {
    let (d, h) = (local(novo - DIFERENCA), local(antigo));
    do_local(Data {
        hora: h.hora,
        minuto: h.minuto,
        ..d
    })
}

pub fn para_filetime(momento: i64) -> FILETIME {
    let n = (momento.clamp(-DIFERENCA, 1 << 38) + DIFERENCA) * POR_SEGUNDO;
    FILETIME {
        dwLowDateTime: n as u32,
        dwHighDateTime: (n >> 32) as u32,
    }
}

const MESES: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

impl Data {
    /// `Dezembro de 2026`.
    pub fn mes_e_ano(self) -> String {
        let m = MESES[usize::from(self.mes.clamp(1, 12)) - 1];
        format!("{}{} de {}", m[..1].to_uppercase(), &m[1..], self.ano)
    }

    /// `27 de dezembro de 2026` e `13:05`, em duas linhas.
    pub fn completa(self) -> String {
        let m = MESES[usize::from(self.mes.clamp(1, 12)) - 1];
        format!(
            "{} de {m} de {}\n{:02}:{:02}",
            self.dia, self.ano, self.hora, self.minuto
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_e_limites() {
        let d = Data {
            ano: 2026,
            mes: 3,
            dia: 7,
            hora: 9,
            minuto: 5,
        };
        assert_eq!(d.mes_e_ano(), "Março de 2026");
        assert_eq!(d.completa(), "7 de março de 2026\n09:05");
        // Meio do dia: o mesmo dia em qualquer fuso das Américas à Europa.
        let d = local(1_798_372_800 + 3600 * 3);
        assert_eq!((d.ano, d.mes, d.dia), (2026, 12, 27));
        // Minutos inteiros, porque a data não guarda os segundos.
        assert_eq!(do_local(local(1_798_372_860)), Some(1_798_372_860));
        assert_eq!(do_local(Data { mes: 13, ..d }), None);
        _ = local(i64::MIN);
        _ = local(i64::MAX);
    }
}
