use bigdecimal::RoundingMode;

/// How to round when an amount has more decimal places than the target allows.
///
/// Money never rounds on its own. Every operation that might need rounding takes a `Rounding`, so
/// the rule is always written down where the rounding happens.
///
/// | Mode | 2.5 | 1.5 | −1.5 | −2.5 | What it does |
/// | --- | --- | --- | --- | --- | --- |
/// | [`Up`](Self::Up) | 3 | 2 | −2 | −3 | Away from zero |
/// | [`Down`](Self::Down) | 2 | 1 | −1 | −2 | Toward zero (truncate) |
/// | [`Ceiling`](Self::Ceiling) | 3 | 2 | −1 | −2 | Toward positive infinity |
/// | [`Floor`](Self::Floor) | 2 | 1 | −2 | −3 | Toward negative infinity |
/// | [`HalfUp`](Self::HalfUp) | 3 | 2 | −2 | −3 | Nearest; ties away from zero |
/// | [`HalfDown`](Self::HalfDown) | 2 | 1 | −1 | −2 | Nearest; ties toward zero |
/// | [`HalfEven`](Self::HalfEven) | 2 | 2 | −2 | −2 | Nearest; ties to the even digit ("banker's rounding") |
///
/// There is deliberately no default. For totals that are added up, [`HalfEven`](Self::HalfEven)
/// avoids a systematic upward drift; for amounts shown to a person, [`HalfUp`](Self::HalfUp) is
/// what most people expect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rounding {
    /// Away from zero.
    Up,
    /// Toward zero.
    Down,
    /// Toward positive infinity.
    Ceiling,
    /// Toward negative infinity.
    Floor,
    /// To the nearest value; a tie goes away from zero.
    HalfUp,
    /// To the nearest value; a tie goes toward zero.
    HalfDown,
    /// To the nearest value; a tie goes to the even neighbour.
    HalfEven,
}

impl Rounding {
    pub(crate) const fn mode(self) -> RoundingMode {
        match self {
            Self::Up => RoundingMode::Up,
            Self::Down => RoundingMode::Down,
            Self::Ceiling => RoundingMode::Ceiling,
            Self::Floor => RoundingMode::Floor,
            Self::HalfUp => RoundingMode::HalfUp,
            Self::HalfDown => RoundingMode::HalfDown,
            Self::HalfEven => RoundingMode::HalfEven,
        }
    }
}
