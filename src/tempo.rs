//! Datas no horário do computador. Os momentos são segundos desde 1970, em UTC.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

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
    let n = (momento.clamp(-DIFERENCA, 1 << 38) + DIFERENCA) * POR_SEGUNDO;
    let f = FILETIME {
        dwLowDateTime: n as u32,
        dwHighDateTime: (n >> 32) as u32,
    };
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
        _ = local(i64::MIN);
        _ = local(i64::MAX);
    }
}
