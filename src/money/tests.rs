use super::*;

fn money(text: &str, currency: Currency) -> Money {
    Money::of(text, currency).unwrap()
}

fn usd(text: &str) -> Money {
    money(text, Currency::USD)
}

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn shown(parts: Vec<Money>) -> Vec<String> {
    parts.iter().map(ToString::to_string).collect()
}

// ------------------------------------------------------------------ construction

#[test]
fn of_accepts_text_decimals_and_integers_but_never_floats() {
    assert_eq!(usd("19.99").to_string(), "19.99 USD");
    assert_eq!(Money::of(d("19.99"), Currency::USD).unwrap().to_string(), "19.99 USD");
    let borrowed = d("19.99");
    assert_eq!(Money::of(&borrowed, Currency::USD).unwrap().to_string(), "19.99 USD");
    assert_eq!(Money::of(20, Currency::USD).unwrap().to_string(), "20.00 USD");
    assert_eq!(Money::of(-20_i64, Currency::USD).unwrap().to_string(), "-20.00 USD");
    assert_eq!(Money::of(String::from("1.5"), Currency::USD).unwrap().to_string(), "1.50 USD");
}

#[test]
fn of_rejects_anything_that_is_not_a_plain_decimal() {
    for bad in [
        "", " ", ".", "-", "+", "abc", "1e3", "1E3", "1,000", "1 000", "19,99", "1.2.3", "--1", "0x10", "NaN", "inf",
        "1_000",
    ] {
        assert_eq!(Money::of(bad, Currency::USD), Err(MoneyError::InvalidAmount { input: bad.to_owned() }), "{bad:?}");
    }
}

#[test]
fn of_accepts_signs_leading_dots_and_surrounding_spaces() {
    assert_eq!(usd("+5").to_string(), "5.00 USD");
    assert_eq!(usd("-5").to_string(), "-5.00 USD");
    assert_eq!(usd(".5").to_string(), "0.50 USD");
    assert_eq!(usd("  7.25  ").to_string(), "7.25 USD");
    assert_eq!(usd("007").to_string(), "7.00 USD");
}

#[test]
fn of_minor_uses_the_currencys_minor_unit() {
    assert_eq!(Money::of_minor(930, Currency::USD).to_string(), "9.30 USD");
    assert_eq!(Money::of_minor(930, Currency::JPY).to_string(), "930 JPY");
    assert_eq!(Money::of_minor(930, Currency::KWD).to_string(), "0.930 KWD");
    assert_eq!(Money::of_minor(-5, Currency::USD).to_string(), "-0.05 USD");
    assert_eq!(Money::of_minor(0, Currency::USD).to_string(), "0.00 USD");
    assert_eq!(Money::of_minor(5_i32, Currency::USD).to_string(), "0.05 USD");
}

#[test]
fn zero_is_zero() {
    let zero = Money::zero(Currency::EUR);
    assert!(zero.is_zero() && !zero.is_positive() && !zero.is_negative());
    assert_eq!(zero.to_string(), "0.00 EUR");
}

#[test]
fn from_columns_joins_two_nullable_columns() {
    assert_eq!(Money::from_columns(None, None), Ok(None));
    assert_eq!(Money::from_columns(Some(d("5")), Some(Currency::USD)), Ok(Some(usd("5"))));
    assert_eq!(Money::from_columns(Some(d("5")), None), Err(MoneyError::IncompleteColumns));
    assert_eq!(Money::from_columns(None, Some(Currency::USD)), Err(MoneyError::IncompleteColumns));
}

// ------------------------------------------------------------------ equality and text

#[test]
fn equality_is_numeric_not_textual() {
    assert_eq!(usd("10"), usd("10.00"));
    assert_eq!(usd("10.0"), usd("10.000000"));
    assert_ne!(usd("10"), usd("10.01"));
    assert_ne!(usd("10"), money("10", Currency::EUR), "same amount, different currency");
}

#[test]
fn display_keeps_at_least_the_currencys_places_and_never_uses_scientific_notation() {
    assert_eq!(usd("19.9").to_string(), "19.90 USD");
    assert_eq!(usd("1000").to_string(), "1000.00 USD");
    assert_eq!(usd("0.00000123").to_string(), "0.00000123 USD");
    assert_eq!(usd("0.000000009").to_string(), "0.000000009 USD");
    assert_eq!(usd("1.50000000").to_string(), "1.50 USD", "trailing zeros beyond the minor unit are dropped");
    assert_eq!(money("1500", Currency::JPY).to_string(), "1500 JPY");
    assert_eq!(usd("12345678901234567890.12345678").to_string(), "12345678901234567890.12345678 USD");
}

#[test]
fn parses_both_orders_and_round_trips_through_display() {
    assert_eq!("19.99 USD".parse::<Money>().unwrap(), usd("19.99"));
    assert_eq!("USD 19.99".parse::<Money>().unwrap(), usd("19.99"));
    assert_eq!("usd -5".parse::<Money>().unwrap(), usd("-5"));
    assert_eq!("  19.99   eur ".parse::<Money>().unwrap(), money("19.99", Currency::EUR));
    for original in [usd("19.99"), usd("0.00000123"), money("-1500", Currency::JPY), usd("0")] {
        assert_eq!(original.to_string().parse::<Money>().unwrap(), original);
    }
}

#[test]
fn parsing_reports_what_was_wrong() {
    assert_eq!("19.99".parse::<Money>(), Err(MoneyError::InvalidFormat { input: "19.99".into() }));
    assert_eq!("".parse::<Money>(), Err(MoneyError::InvalidFormat { input: String::new() }));
    assert_eq!("1 2 USD".parse::<Money>(), Err(MoneyError::InvalidFormat { input: "1 2 USD".into() }));
    assert_eq!("1x USD".parse::<Money>(), Err(MoneyError::InvalidAmount { input: "1x".into() }));
    assert_eq!("USD abc".parse::<Money>(), Err(MoneyError::InvalidAmount { input: "abc".into() }));
    assert_eq!("19.99 ZZZ".parse::<Money>(), Err(MoneyError::UnknownCurrency { code: "ZZZ".into() }));
}

#[test]
fn debug_is_readable() {
    assert_eq!(format!("{:?}", usd("5")), "Money(5.00 USD)");
}

// ------------------------------------------------------------------ minor units

#[test]
fn to_minor_rounds_only_when_told_how() {
    assert_eq!(usd("19.99").to_minor_exact().unwrap(), 1999);
    assert_eq!(usd("19.9").to_minor_exact().unwrap(), 1990);
    assert_eq!(usd("-19.99").to_minor_exact().unwrap(), -1999);
    assert_eq!(money("1500", Currency::JPY).to_minor_exact().unwrap(), 1500);
    assert_eq!(money("1.234", Currency::KWD).to_minor_exact().unwrap(), 1234);

    let half = usd("19.995");
    assert_eq!(half.to_minor(Rounding::HalfUp).unwrap(), 2000);
    assert_eq!(half.to_minor(Rounding::HalfDown).unwrap(), 1999);
    assert_eq!(half.to_minor(Rounding::HalfEven).unwrap(), 2000);
    assert_eq!(half.to_minor(Rounding::Down).unwrap(), 1999);
    assert_eq!(half.to_minor(Rounding::Up).unwrap(), 2000);
}

#[test]
fn to_minor_exact_refuses_to_lose_value() {
    let error = usd("19.999").to_minor_exact().unwrap_err();
    assert_eq!(error, MoneyError::InexactMinorUnits { amount: "19.999".into(), currency: Currency::USD });
    assert!(money("0.5", Currency::JPY).to_minor_exact().is_err());
    // Trailing zeros are not extra precision.
    assert_eq!(usd("19.990000").to_minor_exact().unwrap(), 1999);
}

#[test]
fn to_minor_reports_overflow() {
    let huge = usd("99999999999999999999");
    assert_eq!(huge.to_minor(Rounding::HalfEven), Err(MoneyError::Overflow));
    assert_eq!(usd("92233720368547758.07").to_minor_exact().unwrap(), i64::MAX);
    assert_eq!(usd("92233720368547758.08").to_minor_exact(), Err(MoneyError::Overflow));
}

#[test]
fn has_currency_precision_ignores_trailing_zeros() {
    assert!(usd("19.99").has_currency_precision());
    assert!(usd("19.990000").has_currency_precision());
    assert!(usd("19").has_currency_precision());
    assert!(!usd("19.999").has_currency_precision());
    assert!(money("100", Currency::JPY).has_currency_precision());
    assert!(!money("100.1", Currency::JPY).has_currency_precision());
    assert!(money("1.234", Currency::KWD).has_currency_precision());
}

// ------------------------------------------------------------------ rounding

/// The table in `Rounding`'s documentation, checked cell by cell.
#[test]
fn every_rounding_mode_matches_its_documentation() {
    let cases = [
        // mode, 2.5, 1.5, -1.5, -2.5
        (Rounding::Up, ["3", "2", "-2", "-3"]),
        (Rounding::Down, ["2", "1", "-1", "-2"]),
        (Rounding::Ceiling, ["3", "2", "-1", "-2"]),
        (Rounding::Floor, ["2", "1", "-2", "-3"]),
        (Rounding::HalfUp, ["3", "2", "-2", "-3"]),
        (Rounding::HalfDown, ["2", "1", "-1", "-2"]),
        (Rounding::HalfEven, ["2", "2", "-2", "-2"]),
    ];
    for (mode, expected) in cases {
        for (input, expected) in ["2.5", "1.5", "-1.5", "-2.5"].into_iter().zip(expected) {
            let rounded = usd(input).rounded(0, mode);
            assert_eq!(rounded.amount().to_string(), expected, "{mode:?} {input}");
        }
    }
}

#[test]
fn rounding_to_other_scales() {
    assert_eq!(usd("1.005").rounded_to_currency(Rounding::HalfUp).to_string(), "1.01 USD");
    assert_eq!(usd("1.005").rounded_to_currency(Rounding::HalfEven).to_string(), "1.00 USD");
    assert_eq!(usd("1.015").rounded_to_currency(Rounding::HalfEven).to_string(), "1.02 USD");
    assert_eq!(money("1234.5", Currency::JPY).rounded_to_currency(Rounding::HalfUp).to_string(), "1235 JPY");
    assert_eq!(usd("1234.567").rounded(1, Rounding::HalfUp).plain_amount(), "1234.60");
    assert_eq!(usd("1234.5").rounded(0, Rounding::HalfEven).plain_amount(), "1234.00");
    // To round to tens or hundreds, use an increment.
    let hundreds = usd("1234.56").rounded_to_increment(&d("100"), Rounding::HalfUp).unwrap();
    assert_eq!(hundreds.plain_amount(), "1200.00");
    assert_eq!(usd("0.000000009").rounded_to_storage(Rounding::HalfEven).plain_amount(), "0.00000001");
    assert_eq!(usd("0.000000004").rounded_to_storage(Rounding::HalfEven).plain_amount(), "0.00");
    assert_eq!(Money::STORAGE_SCALE, 8);
}

#[test]
fn rounding_never_changes_the_currency_or_the_original() {
    let original = usd("1.999");
    let rounded = original.rounded_to_currency(Rounding::Down);
    assert_eq!(rounded.currency(), Currency::USD);
    assert_eq!(original.plain_amount(), "1.999");
}

#[test]
fn cash_rounding_to_an_increment() {
    let chf = |text: &str| money(text, Currency::CHF);
    let five = d("0.05");
    let round = |text: &str, mode| chf(text).rounded_to_increment(&five, mode).unwrap().to_string();

    assert_eq!(round("19.97", Rounding::HalfUp), "19.95 CHF");
    assert_eq!(round("19.98", Rounding::HalfUp), "20.00 CHF");
    assert_eq!(round("19.975", Rounding::HalfUp), "20.00 CHF", "exact tie goes away from zero");
    assert_eq!(round("19.975", Rounding::HalfDown), "19.95 CHF");
    assert_eq!(round("19.975", Rounding::HalfEven), "20.00 CHF", "400 is even");
    assert_eq!(round("19.925", Rounding::HalfEven), "19.90 CHF", "398 is even");
    assert_eq!(round("19.91", Rounding::Up), "19.95 CHF");
    assert_eq!(round("19.99", Rounding::Down), "19.95 CHF");
    assert_eq!(round("-19.97", Rounding::HalfUp), "-19.95 CHF");
    assert_eq!(round("-19.97", Rounding::Floor), "-20.00 CHF");
    assert_eq!(round("-19.97", Rounding::Ceiling), "-19.95 CHF");
    assert_eq!(round("20.00", Rounding::Up), "20.00 CHF", "an exact multiple is untouched");
    assert_eq!(round("0.02", Rounding::HalfUp), "0.00 CHF");

    let ten_yen = d("10");
    let yen = money("1234", Currency::JPY).rounded_to_increment(&ten_yen, Rounding::HalfUp).unwrap();
    assert_eq!(yen.to_string(), "1230 JPY");
}

#[test]
fn rounding_increment_must_be_positive() {
    assert_eq!(usd("1").rounded_to_increment(&d("0"), Rounding::HalfUp), Err(MoneyError::InvalidIncrement));
    assert_eq!(usd("1").rounded_to_increment(&d("-0.05"), Rounding::HalfUp), Err(MoneyError::InvalidIncrement));
}

// ------------------------------------------------------------------ arithmetic

#[test]
fn adds_and_subtracts_exactly() {
    assert_eq!(usd("0.10").checked_add(&usd("0.20")).unwrap(), usd("0.30"), "no float drift");
    assert_eq!(usd("10").checked_sub(&usd("0.01")).unwrap(), usd("9.99"));
    assert_eq!(usd("1").checked_sub(&usd("3")).unwrap(), usd("-2"));
    assert_eq!(usd("0.00000001").checked_add(&usd("0.00000002")).unwrap().plain_amount(), "0.00000003");
}

#[test]
fn mixing_currencies_is_an_error_everywhere() {
    let dollars = usd("5");
    let euros = money("5", Currency::EUR);
    let mismatch = MoneyError::CurrencyMismatch { left: Currency::USD, right: Currency::EUR };

    assert_eq!(dollars.checked_add(&euros), Err(mismatch.clone()));
    assert_eq!(dollars.checked_sub(&euros), Err(mismatch.clone()));
    assert_eq!(dollars.checked_cmp(&euros), Err(mismatch.clone()));
    assert_eq!(dollars.checked_min(&euros), Err(mismatch.clone()));
    assert_eq!(dollars.checked_max(&euros), Err(mismatch));
    assert!(!dollars.is_same_currency(&euros));
}

#[test]
fn compares_within_a_currency() {
    assert_eq!(usd("5").checked_cmp(&usd("5.00")), Ok(Ordering::Equal));
    assert_eq!(usd("5").checked_cmp(&usd("6")), Ok(Ordering::Less));
    assert_eq!(usd("-5").checked_cmp(&usd("-6")), Ok(Ordering::Greater));
    assert_eq!(usd("5").checked_min(&usd("6")).unwrap(), usd("5"));
    assert_eq!(usd("5").checked_max(&usd("6")).unwrap(), usd("6"));
    assert_eq!(usd("5").checked_max(&usd("5")).unwrap(), usd("5"));
}

#[test]
fn sums_a_list() {
    let items = [usd("1.10"), usd("2.20"), usd("3.30")];
    assert_eq!(Money::checked_sum(Currency::USD, &items).unwrap(), usd("6.60"));
    assert_eq!(Money::checked_sum(Currency::USD, &[]).unwrap(), Money::zero(Currency::USD));
    assert!(Money::checked_sum(Currency::USD, &[usd("1"), money("1", Currency::EUR)]).is_err());
    assert!(Money::checked_sum(Currency::EUR, &items).is_err(), "even when the first matches the items");
}

#[test]
fn signs() {
    assert_eq!(usd("5").negated(), usd("-5"));
    assert_eq!(usd("-5").abs(), usd("5"));
    assert_eq!(usd("0").negated(), usd("0"));
    assert!(usd("-0.01").is_negative() && usd("0.01").is_positive());
}

#[test]
fn multiplies_exactly_and_keeps_every_digit() {
    assert_eq!(usd("19.99").multiplied_by(&d("0.0825")).plain_amount(), "1.649175");
    assert_eq!(usd("0.00000015").multiplied_by(&d("12345")).plain_amount(), "0.00185175");
    assert_eq!(usd("19.99").times(3), usd("59.97"));
    assert_eq!(usd("19.99").times(0), usd("0"));
    assert_eq!(usd("19.99").times(-1), usd("-19.99"));
}

#[test]
fn divides_with_an_explicit_scale_and_rounding() {
    // `to_plain_string` shows exactly `scale` places, which `plain_amount` would pad to the currency's.
    let div =
        |amount: &str, by: &str, scale, mode| usd(amount).divided_by(&d(by), scale, mode).unwrap().amount().to_string();

    assert_eq!(div("10", "3", 2, Rounding::HalfEven), "3.33");
    assert_eq!(div("10", "3", 2, Rounding::Up), "3.34");
    assert_eq!(div("10", "3", 2, Rounding::Down), "3.33");
    assert_eq!(div("20", "3", 2, Rounding::HalfEven), "6.67");
    assert_eq!(div("1", "8", 2, Rounding::HalfUp), "0.13", "0.125 tie rounds away");
    assert_eq!(div("1", "8", 2, Rounding::HalfDown), "0.12");
    assert_eq!(div("1", "8", 2, Rounding::HalfEven), "0.12", "0.125 -> even neighbour");
    assert_eq!(div("3", "8", 2, Rounding::HalfEven), "0.38", "0.375 -> even neighbour");
    assert_eq!(div("-10", "3", 2, Rounding::Floor), "-3.34");
    assert_eq!(div("10", "-3", 2, Rounding::Ceiling), "-3.33");
    assert_eq!(div("10", "0.5", 2, Rounding::HalfEven), "20.00");
    assert_eq!(div("7", "2", 0, Rounding::HalfEven), "4");
    assert_eq!(div("0.01", "3", 8, Rounding::HalfEven), "0.00333333");
    assert_eq!(div("123456.78", "0.001", 0, Rounding::HalfEven), "123456780");
}

#[test]
fn dividing_by_zero_is_an_error() {
    assert_eq!(usd("1").divided_by(&d("0"), 2, Rounding::HalfUp), Err(MoneyError::DivisionByZero));
    assert_eq!(usd("1").divided_by(&d("0.000"), 2, Rounding::HalfUp), Err(MoneyError::DivisionByZero));
}

// ------------------------------------------------------------------ allocation

#[test]
fn allocation_never_loses_or_invents_a_cent() {
    assert_eq!(shown(usd("100").allocate(&[1, 1, 1]).unwrap()), ["33.34 USD", "33.33 USD", "33.33 USD"]);
    assert_eq!(shown(usd("0.05").allocate(&[3, 7]).unwrap()), ["0.02 USD", "0.03 USD"]);
    assert_eq!(shown(usd("0.01").allocate(&[1, 1]).unwrap()), ["0.01 USD", "0.00 USD"]);
    assert_eq!(shown(usd("100").allocate(&[70, 30]).unwrap()), ["70.00 USD", "30.00 USD"]);
    assert_eq!(shown(usd("100").allocate(&[1]).unwrap()), ["100.00 USD"]);
}

#[test]
fn allocation_gives_zero_ratios_nothing() {
    assert_eq!(shown(usd("0.05").allocate(&[0, 1, 1]).unwrap()), ["0.00 USD", "0.03 USD", "0.02 USD"]);
    assert_eq!(shown(usd("100").allocate(&[70, 30, 0]).unwrap()), ["70.00 USD", "30.00 USD", "0.00 USD"]);
}

#[test]
fn allocation_handles_negatives_and_other_minor_units() {
    assert_eq!(shown(usd("-100").allocate(&[1, 1, 1]).unwrap()), ["-33.34 USD", "-33.33 USD", "-33.33 USD"]);
    assert_eq!(shown(money("100", Currency::JPY).allocate(&[1, 1, 1]).unwrap()), ["34 JPY", "33 JPY", "33 JPY"]);
    assert_eq!(shown(money("1", Currency::KWD).allocate(&[1, 1, 1]).unwrap()), ["0.334 KWD", "0.333 KWD", "0.333 KWD"]);
    assert_eq!(shown(usd("0").allocate(&[1, 2]).unwrap()), ["0.00 USD", "0.00 USD"]);
}

#[test]
fn allocation_keeps_finer_precision_than_the_minor_unit() {
    // Fractional cents are split at their own precision, not rounded to cents first.
    assert_eq!(shown(usd("0.00000005").allocate(&[1, 1]).unwrap()), ["0.00000003 USD", "0.00000002 USD"]);
}

#[test]
fn allocation_errors() {
    let invalid = |reason| Err(MoneyError::InvalidAllocation { reason });
    assert_eq!(usd("1").allocate(&[]), invalid("at least one ratio is required"));
    assert_eq!(usd("1").allocate(&[0, 0]), invalid("the ratios cannot all be zero"));
    assert_eq!(usd("1").split(0), invalid("cannot split into zero parts"));
}

#[test]
fn split_is_an_equal_allocation() {
    assert_eq!(shown(usd("10").split(3).unwrap()), ["3.34 USD", "3.33 USD", "3.33 USD"]);
    assert_eq!(usd("10").split(1).unwrap(), vec![usd("10")]);
}

/// A property check without a random-number crate: many amounts, many ratio lists.
#[test]
fn allocation_parts_always_sum_to_the_whole_and_differ_by_at_most_one_unit() {
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move |bound: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % bound
    };

    for currency in [Currency::USD, Currency::JPY, Currency::KWD] {
        for _ in 0..400 {
            let minor = i64::try_from(next(2_000_000_000)).unwrap() - 1_000_000_000;
            let whole = Money::of_minor(minor, currency);
            let count = 1 + next(7) as usize;
            let ratios: Vec<u32> = (0..count).map(|_| u32::try_from(next(50)).unwrap()).collect();
            if ratios.iter().all(|&ratio| ratio == 0) {
                continue;
            }

            let parts = whole.allocate(&ratios).unwrap();
            assert_eq!(parts.len(), ratios.len());
            assert_eq!(Money::checked_sum(currency, &parts).unwrap(), whole, "{minor} {ratios:?}");

            let total: u64 = ratios.iter().map(|&r| u64::from(r)).sum();
            let unit = Money::of_minor(1, currency);
            for (part, &ratio) in parts.iter().zip(&ratios) {
                if ratio == 0 {
                    assert!(part.is_zero(), "a zero ratio gets nothing");
                }
                // Each part is within one smallest unit of its exact share.
                let exact = whole
                    .multiplied_by(&Decimal::from(ratio))
                    .divided_by(&Decimal::from(total), 12, Rounding::HalfEven)
                    .unwrap();
                let difference = part.checked_sub(&exact).unwrap().abs();
                assert!(difference.checked_cmp(&unit).unwrap() != Ordering::Greater, "{part} vs {exact}");
            }
        }
    }
}

// ------------------------------------------------------------------ serde

#[test]
fn serializes_the_amount_as_text() {
    let json = serde_json::to_value(usd("19.99")).unwrap();
    assert_eq!(json, serde_json::json!({"amount": "19.99", "currency": "USD"}));

    assert_eq!(
        serde_json::to_value(usd("0.00000123")).unwrap(),
        serde_json::json!({"amount": "0.00000123", "currency": "USD"}),
        "never scientific notation"
    );
    assert_eq!(
        serde_json::to_value(money("1500", Currency::JPY)).unwrap(),
        serde_json::json!({"amount": "1500", "currency": "JPY"})
    );
    assert_eq!(serde_json::to_value(usd("5")).unwrap()["amount"], "5.00");
}

#[test]
fn deserializes_objects_and_text() {
    let parse = |json: &str| serde_json::from_str::<Money>(json);

    assert_eq!(parse(r#"{"amount":"19.99","currency":"USD"}"#).unwrap(), usd("19.99"));
    assert_eq!(parse(r#"{"amount":"19.99","currency":"usd"}"#).unwrap(), usd("19.99"));
    assert_eq!(parse(r#"{"amount":20,"currency":"EUR"}"#).unwrap(), money("20", Currency::EUR));
    assert_eq!(parse(r#""19.99 USD""#).unwrap(), usd("19.99"));
    assert_eq!(parse(r#""EUR 5""#).unwrap(), money("5", Currency::EUR));
}

#[test]
fn deserialization_rejects_bad_money_with_a_reason() {
    let parse = |json: &str| serde_json::from_str::<Money>(json).unwrap_err().to_string();

    assert!(parse(r#"{"amount":"19.99","currency":"ZZZ"}"#).contains("ISO 4217"));
    assert!(parse(r#"{"amount":"abc","currency":"USD"}"#).contains("the amount is not valid"));
    assert!(parse(r#"{"amount":true,"currency":"USD"}"#).contains("the amount is not valid"));
    assert!(parse(r#"{"amount":"1","currency":"USD","amount":"2"}"#).contains("duplicate field `amount`"));
    assert!(parse(r#"{"amount":"1"}"#).contains("currency"));
    assert!(parse(r#"{"currency":"USD"}"#).contains("amount"));
    assert!(parse(r#"{"amount":"1","currency":"USD","curency":"EUR"}"#).contains("curency"), "typos are not ignored");
    assert!(parse(r#""19.99""#).contains("not money"));
    assert!(parse("19.99").contains("expected money"), "a bare number is not money: {}", parse("19.99"));
    assert!(parse("null").contains("money"));
    assert!(parse("[1, 2]").contains("money"));
}

enum JsonNumberKind {
    Float,
    Exact,
}

struct JsonNumberKindProbe;

impl<'de> serde::de::Visitor<'de> for JsonNumberKindProbe {
    type Value = JsonNumberKind;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a fractional JSON number")
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(JsonNumberKind::Float)
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
        Ok(JsonNumberKind::Exact)
    }
}

impl<'de> serde::Deserialize<'de> for JsonNumberKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonNumberKindProbe)
    }
}

fn serde_json_reads_fractions_exactly() -> bool {
    matches!(serde_json::from_str::<JsonNumberKind>("0.1"), Ok(JsonNumberKind::Exact))
}

#[test]
fn a_json_number_never_passes_through_a_float() {
    // 0.1 + 0.2 style traps: serde_json reads a fractional number as a float unless its
    // arbitrary-precision feature is on. Either way, the amount must keep every digit or be refused.
    let digits = "0.30000000000000004";
    let parsed = serde_json::from_str::<Money>(&format!(r#"{{"amount":{digits},"currency":"USD"}}"#));

    if serde_json_reads_fractions_exactly() {
        assert_eq!(parsed.unwrap().plain_amount(), digits);
    } else {
        let error = parsed.unwrap_err();
        assert!(error.to_string().contains("never a float"), "{error}");
    }
}

#[test]
fn json_round_trips() {
    for original in [usd("19.99"), usd("-0.00000123"), money("1500", Currency::JPY), usd("0")] {
        let json = serde_json::to_string(&original).unwrap();
        assert_eq!(serde_json::from_str::<Money>(&json).unwrap(), original, "{json}");
    }
}

// ------------------------------------------------------------------ formatting

#[test]
fn formats_for_people() {
    assert_eq!(usd("1234.5").format(), "$1,234.50");
    assert_eq!(usd("0").format(), "$0.00");
    assert_eq!(usd("999.999").format(), "$1,000.00");
    assert_eq!(usd("1234567.891").format(), "$1,234,567.89");
    assert_eq!(usd("-5").format(), "-$5.00");
    assert_eq!(usd("-0.001").format(), "$0.00", "a negative that rounds to zero has no sign");
    assert_eq!(money("1500", Currency::JPY).format(), "¥1,500");
    assert_eq!(money("1.5", Currency::KWD).format(), "KWD\u{a0}1.500", "a word-like marker gets a space");
    assert_eq!(money("12", Currency::EUR).format(), "€12.00");
    assert_eq!(money("12", Currency::CAD).format(), "CA$12.00");
    assert_eq!(money("12", Currency::CHF).format(), "CHF\u{a0}12.00");
}

#[test]
fn format_options() {
    let price = money("1234.5", Currency::EUR);

    assert_eq!(price.format_with(&MoneyFormat::new().code()), "EUR\u{a0}1,234.50");
    assert_eq!(price.format_with(&MoneyFormat::new().no_symbol()), "1,234.50");
    assert_eq!(price.format_with(&MoneyFormat::new().no_grouping()), "€1234.50");
    assert_eq!(price.format_with(&MoneyFormat::new().symbol_after()), "1,234.50\u{a0}€");
    assert_eq!(price.format_with(&MoneyFormat::new().symbol_after().symbol_before()), "€1,234.50");
    assert_eq!(
        price.format_with(&MoneyFormat::new().decimal_separator(',').group_separator('.').symbol_after()),
        "1.234,50\u{a0}€"
    );
    assert_eq!(price.format_with(&MoneyFormat::new().fraction_digits(0)), "€1,235");
    assert_eq!(price.format_with(&MoneyFormat::new().fraction_digits(3)), "€1,234.500");
    assert_eq!(price.format_with(&MoneyFormat::new().code().symbol()), "€1,234.50");
}

#[test]
fn fraction_ranges_trim_zeros_but_never_below_the_minimum() {
    let precise = MoneyFormat::new().fraction_range(2, 8);
    assert_eq!(usd("0.00185175").format_with(&precise), "$0.00185175");
    assert_eq!(usd("1.5").format_with(&precise), "$1.50");
    assert_eq!(usd("1.50000000").format_with(&precise), "$1.50");
    assert_eq!(usd("1.123456789").format_with(&precise), "$1.12345679");
    assert_eq!(usd("0.000000009").format_with(&precise), "$0.00000001");
    let loose = MoneyFormat::new().fraction_range(0, 2);
    assert_eq!(usd("5").format_with(&loose), "$5");
    assert_eq!(usd("5.10").format_with(&loose), "$5.1");
    assert_eq!(usd("5.129").format_with(&loose), "$5.13");
    // A minimum above the maximum is clamped, not honoured.
    assert_eq!(usd("5").format_with(&MoneyFormat::new().fraction_range(9, 1)), "$5.0");
}

#[test]
fn display_rounding_is_chosen_not_assumed() {
    let half = usd("0.125");
    assert_eq!(half.format(), "$0.13", "HalfUp by default");
    assert_eq!(half.format_with(&MoneyFormat::new().rounding(Rounding::HalfEven)), "$0.12");
    assert_eq!(half.format_with(&MoneyFormat::new().rounding(Rounding::Down)), "$0.12");
    assert_eq!(half.plain_amount(), "0.125", "formatting never changes the amount");
}

#[test]
fn groups_digits_correctly_at_every_length() {
    for (amount, expected) in [
        ("1", "1"),
        ("12", "12"),
        ("123", "123"),
        ("1234", "1,234"),
        ("12345", "12,345"),
        ("123456", "123,456"),
        ("1234567", "1,234,567"),
        ("12345678", "12,345,678"),
    ] {
        assert_eq!(usd(amount).format_with(&MoneyFormat::new().no_symbol().fraction_digits(0)), expected);
    }
}

// ------------------------------------------------------------------ hostile and absurd input

#[test]
fn an_amount_with_an_absurd_exponent_is_rejected_everywhere_it_enters() {
    for hostile in
        ["1e999999999", "1E+999999999", "1e-999999999", "9".repeat(101).as_str(), &format!("0.{}1", "0".repeat(100))]
    {
        // Text: rejected before it is even parsed into a number, or by the bound.
        let error = Money::of(hostile, Currency::USD).unwrap_err();
        assert!(matches!(error, MoneyError::InvalidAmount { .. } | MoneyError::OutOfRange { .. }), "{error}");
        assert!(
            serde_json::from_str::<Money>(&format!(r#"{{"amount":"{hostile}","currency":"USD"}}"#)).is_err(),
            "{hostile}"
        );
    }
}

#[test]
fn a_hostile_decimal_cannot_become_money_through_of() {
    // The framework refuses to parse an exponent beyond 1000, but arithmetic can still build one.
    let huge: Decimal = "1e1000".parse::<Decimal>().unwrap() * "1e1000".parse::<Decimal>().unwrap();

    assert!(matches!(Money::of(huge.clone(), Currency::USD), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(Money::of(&huge, Currency::USD), Err(MoneyError::OutOfRange { .. })));
}

#[test]
fn a_json_number_with_an_absurd_exponent_is_rejected() {
    let parse = |json: &str| serde_json::from_str::<Money>(json);

    assert!(parse(r#"{"amount":1e1000,"currency":"USD"}"#).is_err());
    assert!(parse(r#"{"amount":1E+400,"currency":"USD"}"#).is_err());
    // serde_json reads any number with an exponent as a float, so a small one is refused too.
    assert!(parse(r#"{"amount":1e3,"currency":"USD"}"#).is_err());
}

#[test]
fn object_amounts_are_as_strict_as_text_amounts() {
    let parse = |json: &str| serde_json::from_str::<Money>(json);

    assert_eq!(parse(r#"{"amount":" 5 ","currency":"USD"}"#).unwrap().plain_amount(), "5.00", "trimmed, like text");
    for bad in ["1_000.5", "1e3", "1,000", "abc", ""] {
        assert!(parse(&format!(r#"{{"amount":"{bad}","currency":"USD"}}"#)).is_err(), "{bad:?}");
    }
}

/// `Money::new` can't fail, so a hostile `Decimal` can reach it. Nothing may allocate a billion digits.
#[test]
fn a_hostile_money_value_never_allocates_a_billion_digits() {
    let hostile = Money::new("1e1000".parse().unwrap(), Currency::USD);
    let ordinary = usd("1");

    // The framework prints up to 1,024 digits in full, and only beyond that with an exponent.
    let printed = format!("1{}", "0".repeat(1000));

    assert_eq!(hostile.to_string(), format!("{printed} USD"), "printed as it is");
    assert_eq!(hostile.format(), format!("{printed} USD"));
    assert_eq!(format!("{hostile:?}"), format!("Money({printed} USD)"));
    assert_eq!(serde_json::to_value(&hostile).unwrap()["amount"], printed);
    assert!(matches!(hostile.checked_add(&ordinary), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(ordinary.checked_sub(&hostile), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.checked_cmp(&ordinary), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.to_minor(Rounding::Down), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.to_minor_exact(), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.allocate(&[1, 1]), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.divided_by(&d("3"), 2, Rounding::Down), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(ordinary.divided_by(&hostile.amount, 2, Rounding::Down), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(hostile.rounded_to_increment(&d("5"), Rounding::Down), Err(MoneyError::OutOfRange { .. })));
    assert!(matches!(
        ordinary.rounded_to_increment(&hostile.amount, Rounding::Down),
        Err(MoneyError::OutOfRange { .. })
    ));
    // Rounding can't report an error, so it hands the value back unchanged.
    assert_eq!(hostile.rounded_to_currency(Rounding::Down), hostile);
}

#[test]
fn the_documented_bounds_are_exactly_the_limits() {
    assert!(Money::of("9".repeat(100), Currency::USD).is_ok(), "100 digits");
    assert!(Money::of("9".repeat(101), Currency::USD).is_err(), "101 digits");
    assert!(Money::of(format!("0.{}1", "0".repeat(99)), Currency::USD).is_ok(), "100 places");
    assert!(Money::of(format!("0.{}1", "0".repeat(100)), Currency::USD).is_err(), "101 places");
}

#[test]
fn split_refuses_an_absurd_number_of_parts() {
    assert!(matches!(
        usd("1").split(u32::MAX),
        Err(MoneyError::InvalidAllocation { reason }) if reason.contains("too many parts")
    ));
    assert!(matches!(usd("1").split(Money::MAX_SPLIT_PARTS + 1), Err(MoneyError::InvalidAllocation { .. })));
    // The limit itself is allowed, and still adds up.
    let parts = usd("1000").split(Money::MAX_SPLIT_PARTS).unwrap();
    assert_eq!(parts.len(), Money::MAX_SPLIT_PARTS as usize);
    assert_eq!(Money::checked_sum(Currency::USD, &parts).unwrap(), usd("1000"));
}

#[test]
fn rounding_and_division_take_a_bounded_scale() {
    // The largest scale a `u8` allows works, and is cheap.
    assert_eq!(usd("1").rounded(u8::MAX, Rounding::Down).amount().fractional_digit_count(), 255);
    let quotient = usd("1").divided_by(&d("3"), u8::MAX, Rounding::Down).unwrap();
    assert_eq!(quotient.amount().fractional_digit_count(), 255);
}

#[test]
fn trailing_dot_amounts_are_accepted_and_documented() {
    assert_eq!(usd("5.").plain_amount(), "5.00");
    assert_eq!(usd("-5.").plain_amount(), "-5.00");
    assert!(Money::of(".", Currency::USD).is_err());
}

#[test]
fn fits_storage_matches_the_default_column() {
    for (amount, fits) in [
        ("0", true),
        ("-9999999999999999.99999999", true),
        ("9999999999999999.99999999", true),
        ("10000000000000000", false),
        ("0.123456789", false),
        ("0.12345678", true),
        ("1.100000000", true), // trailing zeros don't count
        ("1e15", true),
        ("1e16", false),
    ] {
        let money = Money::new(d(amount), Currency::USD);
        assert_eq!(money.fits_storage(), fits, "{amount}");
    }
    assert!(!Money::new(d("1e1000") * d("1e1000"), Currency::USD).fits_storage(), "out of range never fits");
}
