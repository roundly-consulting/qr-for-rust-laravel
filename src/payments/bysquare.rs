//! PAY by square payment documents (by square specification 1.0.0 / 1.1.0 / 1.2.0).

use laravel::time::civil::Date;
use money_for_rust_laravel::Money;

use super::amounts;
use crate::banking::{Bic, Iban};
use crate::enums::{
    BySquareVersion, DirectDebitScheme, DirectDebitType, EciMode, ErrorCorrection, Month, PaymentType, Periodicity,
    Segmentation, Sensitivity,
};
use crate::error::{BySquareDecode, Problem, QrError, payload};
use crate::payloads::{LockedOption, Payload, PayloadRequirements, clean_text, trans};
use crate::{lzma, php};

const TYPE: &str = "PAY by square";

/// A cleaned, trimmed text field, `None` when blank.
fn text(value: Option<&str>, field: &str, max: usize) -> Result<Option<String>, QrError> {
    let Some(value) = value.map(|value| php::trim(&clean_text(value)).to_owned()) else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(payload(TYPE, field, Problem::TooLong(max)));
    }
    Ok(Some(value))
}

/// A symbol: up to `digits` digits (empty allowed).
fn assert_symbol(value: Option<&str>, field: &str, digits: usize) -> Result<(), QrError> {
    if value.is_some_and(|value| value.len() > digits || !value.bytes().all(|byte| byte.is_ascii_digit())) {
        return Err(payload(TYPE, field, Problem::InvalidFormat));
    }
    Ok(())
}

/// The field as written when deburring is on: cleaned, transliterated to ASCII and trimmed.
pub(crate) fn deburr(value: &str) -> String {
    php::trim(&sluggable_for_rust_laravel::to_ascii(&clean_text(value), "en")).to_owned()
}

/// An account of a payment: an IBAN and an optional BIC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccount {
    iban: Iban,
    bic: Option<Bic>,
}

impl BankAccount {
    /// An account; a blank `bic` is none.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an invalid IBAN or BIC.
    pub fn new(iban: &str, bic: Option<&str>) -> Result<Self, QrError> {
        let iban = Iban::parse(iban)?;
        let bic = match bic {
            Some(bic) if !php::trim(bic).is_empty() => Some(Bic::parse(bic)?),
            _ => None,
        };
        Ok(Self { iban, bic })
    }

    /// The IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The BIC.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }
}

/// The payee (by square 1.1.0+; the name is mandatory from 1.2.0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beneficiary {
    name: String,
    street: Option<String>,
    city: Option<String>,
}

impl Beneficiary {
    /// The longest name, street or city, in characters.
    pub const MAX_LENGTH: usize = 70;

    /// A payee.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a blank name or a field over 70 characters.
    pub fn new(name: &str, street: Option<&str>, city: Option<&str>) -> Result<Self, QrError> {
        let name = text(Some(name), "beneficiary.name", Self::MAX_LENGTH)?
            .ok_or_else(|| payload(TYPE, "beneficiary.name", Problem::Required))?;
        Ok(Self {
            name,
            street: text(street, "beneficiary.street", Self::MAX_LENGTH)?,
            city: text(city, "beneficiary.city", Self::MAX_LENGTH)?,
        })
    }

    /// The name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The street.
    pub fn street(&self) -> Option<&str> {
        self.street.as_deref()
    }

    /// The city.
    pub fn city(&self) -> Option<&str> {
        self.city.as_deref()
    }
}

/// The standing-order extension: how often, on which day (1–7 = weekday for weekly periods,
/// 1–31 otherwise; none for daily), in which months and until when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandingOrderDetails {
    periodicity: Periodicity,
    day: Option<u32>,
    months: Vec<Month>,
    last_date: Option<Date>,
}

impl StandingOrderDetails {
    /// The extension.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a day on a daily order or outside its range.
    pub fn new(
        periodicity: Periodicity,
        day: Option<u32>,
        months: Vec<Month>,
        last_date: Option<Date>,
    ) -> Result<Self, QrError> {
        if let Some(day) = day {
            let max = if periodicity.uses_weekday() { 7 } else { 31 };
            if periodicity == Periodicity::Daily || !(1..=max).contains(&day) {
                return Err(payload(TYPE, "standingOrder.day", Problem::OutOfRange));
            }
        }
        Ok(Self {
            periodicity,
            day,
            months,
            last_date,
        })
    }
}

/// The direct-debit extension. Scheme and type serialise as empty fields when unset.
#[derive(Clone, Debug, Default)]
pub struct DirectDebitDetails {
    scheme: Option<DirectDebitScheme>,
    kind: Option<DirectDebitType>,
    variable_symbol: Option<String>,
    specific_symbol: Option<String>,
    originators_reference: Option<String>,
    mandate_id: Option<String>,
    creditor_id: Option<String>,
    contract_id: Option<String>,
    max_amount: Option<Money>,
    valid_till: Option<Date>,
}

macro_rules! string_setters {
    ($($(#[$meta:meta])* $field:ident),+ $(,)?) => {
        $(
            $(#[$meta])*
            #[must_use]
            pub fn $field(mut self, value: impl Into<String>) -> Self {
                self.$field = Some(value.into());
                self
            }
        )+
    };
}

impl DirectDebitDetails {
    /// An empty extension; its fields are checked when the payment is built.
    pub fn new() -> Self {
        Self::default()
    }

    /// The scheme.
    #[must_use]
    pub fn scheme(mut self, scheme: DirectDebitScheme) -> Self {
        self.scheme = Some(scheme);
        self
    }

    /// The type.
    #[must_use]
    pub fn kind(mut self, kind: DirectDebitType) -> Self {
        self.kind = Some(kind);
        self
    }

    string_setters! {
        /// The variable symbol (up to 10 digits).
        variable_symbol,
        /// The specific symbol (up to 10 digits).
        specific_symbol,
        /// The originator's reference (up to 35 characters).
        originators_reference,
        /// The mandate id (up to 35 characters).
        mandate_id,
        /// The creditor id (up to 35 characters).
        creditor_id,
        /// The contract id (up to 35 characters).
        contract_id,
    }

    /// The largest amount, in the payment's currency.
    #[must_use]
    pub fn max_amount(mut self, amount: Money) -> Self {
        self.max_amount = Some(amount);
        self
    }

    /// The last day the mandate is valid.
    #[must_use]
    pub fn valid_till(mut self, date: Date) -> Self {
        self.valid_till = Some(date);
        self
    }

    fn check(mut self) -> Result<Self, QrError> {
        assert_symbol(self.variable_symbol.as_deref(), "directDebit.variableSymbol", 10)?;
        assert_symbol(self.specific_symbol.as_deref(), "directDebit.specificSymbol", 10)?;
        self.originators_reference = text(
            self.originators_reference.as_deref(),
            "directDebit.originatorsReference",
            35,
        )?;
        for (field, value) in [
            ("directDebit.mandateId", &self.mandate_id),
            ("directDebit.creditorId", &self.creditor_id),
            ("directDebit.contractId", &self.contract_id),
        ] {
            if value
                .as_deref()
                .is_some_and(|value| clean_text(value).chars().count() > 35)
            {
                return Err(payload(TYPE, field, Problem::TooLong(35)));
            }
        }
        Ok(self)
    }
}

/// One payment of a document: a payment order, a standing order or a direct debit.
#[derive(Clone, Debug)]
pub struct Payment {
    kind: PaymentType,
    amount: Option<Money>,
    currency: String,
    accounts: Vec<BankAccount>,
    beneficiary: Option<Beneficiary>,
    due_date: Option<Date>,
    variable_symbol: Option<String>,
    constant_symbol: Option<String>,
    specific_symbol: Option<String>,
    originators_reference: Option<String>,
    note: Option<String>,
    standing_order: Option<StandingOrderDetails>,
    direct_debit: Option<DirectDebitDetails>,
}

/// Builds a [`Payment`]; [`PaymentBuilder::build`] checks it.
#[derive(Clone, Debug)]
#[must_use]
pub struct PaymentBuilder {
    kind: PaymentType,
    amount: Option<Money>,
    accounts: Vec<BankAccount>,
    beneficiary: Option<Beneficiary>,
    due_date: Option<Date>,
    variable_symbol: Option<String>,
    constant_symbol: Option<String>,
    specific_symbol: Option<String>,
    originators_reference: Option<String>,
    note: Option<String>,
    currency: Option<String>,
    standing_order: Option<StandingOrderDetails>,
    direct_debit: Option<DirectDebitDetails>,
}

impl PaymentBuilder {
    /// The payee.
    pub fn beneficiary(mut self, beneficiary: Beneficiary) -> Self {
        self.beneficiary = Some(beneficiary);
        self
    }

    /// The due date.
    pub fn due_date(mut self, date: Date) -> Self {
        self.due_date = Some(date);
        self
    }

    string_setters! {
        /// The variable symbol (up to 10 digits).
        variable_symbol,
        /// The constant symbol (up to 4 digits).
        constant_symbol,
        /// The specific symbol (up to 10 digits).
        specific_symbol,
        /// The originator's reference (up to 35 characters).
        originators_reference,
        /// The note for the payer (up to 140 characters).
        note,
        /// The ISO currency of an amount-less payment (or the amount's own, to check it).
        currency,
    }

    /// The checked payment.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a non-ISO, mismatched or out-of-range amount, a missing
    /// or unknown currency, no or over 99 accounts, a malformed symbol, over-long text, or a
    /// direct-debit maximum in another currency.
    pub fn build(self) -> Result<Payment, QrError> {
        let currency = if let Some(amount) = &self.amount {
            if !amount.currency().is_iso() {
                return Err(payload(TYPE, "amount", Problem::CurrencyNotIso));
            }
            if self
                .currency
                .as_deref()
                .is_some_and(|code| !amounts::same_currency(amount, code))
            {
                return Err(payload(TYPE, "currency", Problem::CurrencyMismatch));
            }
            if !amounts::fits_by_square_amount(amount) {
                return Err(payload(TYPE, "amount", Problem::OutOfRange));
            }
            amount.currency().code().to_owned()
        } else {
            let code = php::trim(self.currency.as_deref().unwrap_or_default()).to_ascii_uppercase();
            if code.is_empty() {
                return Err(payload(TYPE, "currency", Problem::Required));
            }
            if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) || !amounts::is_iso_code(&code) {
                return Err(payload(TYPE, "currency", Problem::CurrencyNotIso));
            }
            code
        };
        if self.accounts.is_empty() {
            return Err(payload(TYPE, "accounts", Problem::Required));
        }
        if self.accounts.len() > Payment::MAX_ACCOUNTS {
            return Err(payload(TYPE, "accounts", Problem::OutOfRange));
        }
        assert_symbol(self.variable_symbol.as_deref(), "variableSymbol", 10)?;
        assert_symbol(self.constant_symbol.as_deref(), "constantSymbol", 4)?;
        assert_symbol(self.specific_symbol.as_deref(), "specificSymbol", 10)?;
        let originators_reference = text(self.originators_reference.as_deref(), "originatorsReference", 35)?;
        let note = text(self.note.as_deref(), "note", 140)?;
        let direct_debit = self.direct_debit.map(DirectDebitDetails::check).transpose()?;
        if let Some(max) = direct_debit.as_ref().and_then(|debit| debit.max_amount.as_ref())
            && (!amounts::same_currency(max, &currency) || !amounts::fits_by_square_amount(max))
        {
            return Err(payload(TYPE, "directDebit.maxAmount", Problem::CurrencyMismatch));
        }
        Ok(Payment {
            kind: self.kind,
            amount: self.amount,
            currency,
            accounts: self.accounts,
            beneficiary: self.beneficiary,
            due_date: self.due_date,
            variable_symbol: self.variable_symbol,
            constant_symbol: self.constant_symbol,
            specific_symbol: self.specific_symbol,
            originators_reference,
            note,
            standing_order: self.standing_order,
            direct_debit,
        })
    }
}

impl Payment {
    /// The most accounts one payment holds.
    pub const MAX_ACCOUNTS: usize = 99;

    fn builder(kind: PaymentType, amount: Option<Money>, accounts: Vec<BankAccount>) -> PaymentBuilder {
        PaymentBuilder {
            kind,
            amount,
            accounts,
            beneficiary: None,
            due_date: None,
            variable_symbol: None,
            constant_symbol: None,
            specific_symbol: None,
            originators_reference: None,
            note: None,
            currency: None,
            standing_order: None,
            direct_debit: None,
        }
    }

    /// A payment order of `amount` (`None` for a voluntary amount; then give the currency) to
    /// one of `accounts` (1–99, the first preferred).
    pub fn order(amount: Option<Money>, accounts: Vec<BankAccount>) -> PaymentBuilder {
        Self::builder(PaymentType::PaymentOrder, amount, accounts)
    }

    /// A standing order.
    pub fn standing_order(
        details: StandingOrderDetails,
        amount: Option<Money>,
        accounts: Vec<BankAccount>,
    ) -> PaymentBuilder {
        PaymentBuilder {
            standing_order: Some(details),
            ..Self::builder(PaymentType::StandingOrder, amount, accounts)
        }
    }

    /// A direct debit.
    pub fn direct_debit(
        details: DirectDebitDetails,
        amount: Option<Money>,
        accounts: Vec<BankAccount>,
    ) -> PaymentBuilder {
        PaymentBuilder {
            direct_debit: Some(details),
            ..Self::builder(PaymentType::DirectDebit, amount, accounts)
        }
    }

    /// The type.
    pub fn kind(&self) -> PaymentType {
        self.kind
    }

    /// The amount.
    pub fn amount(&self) -> Option<&Money> {
        self.amount.as_ref()
    }

    /// The ISO currency code.
    pub fn currency(&self) -> &str {
        &self.currency
    }

    /// The accounts.
    pub fn accounts(&self) -> &[BankAccount] {
        &self.accounts
    }

    /// The payee.
    pub fn beneficiary(&self) -> Option<&Beneficiary> {
        self.beneficiary.as_ref()
    }
}

/// A PAY by square document: one or more payments, the first being the preferred one. The
/// code is a base32hex string, one alphanumeric QR segment.
#[derive(Clone, Debug)]
pub struct PayBySquare {
    payments: Vec<Payment>,
    invoice_id: Option<String>,
    version: Option<BySquareVersion>,
    deburr: Option<bool>,
}

impl PayBySquare {
    /// The most payments a document holds.
    pub const MAX_PAYMENTS: usize = 99;

    /// A document of `payments` (1–99, the first preferred).
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for no or too many payments, or an invoice id over 10
    /// characters.
    pub fn new(payments: Vec<Payment>, invoice_id: Option<&str>) -> Result<Self, QrError> {
        if payments.is_empty() {
            return Err(payload(TYPE, "payments", Problem::Required));
        }
        if payments.len() > Self::MAX_PAYMENTS {
            return Err(payload(TYPE, "payments", Problem::OutOfRange));
        }
        let invoice_id = text(invoice_id, "invoiceId", 10)?;
        Ok(Self {
            payments,
            invoice_id,
            version: None,
            deburr: None,
        })
    }

    /// With a specification version (the `qr` configuration's when unset).
    #[must_use]
    pub fn version(mut self, version: BySquareVersion) -> Self {
        self.version = Some(version);
        self
    }

    /// Whether the note and beneficiary are transliterated to ASCII (the configuration's when
    /// unset).
    #[must_use]
    pub fn deburr(mut self, deburr: bool) -> Self {
        self.deburr = Some(deburr);
        self
    }

    /// Fills the settings left unset.
    #[must_use]
    pub fn with_defaults(mut self, version: BySquareVersion, deburr: bool) -> Self {
        self.version = self.version.or(Some(version));
        self.deburr = self.deburr.or(Some(deburr));
        self
    }

    /// The payments.
    pub fn payments(&self) -> &[Payment] {
        &self.payments
    }

    /// The invoice id.
    pub fn invoice_id(&self) -> Option<&str> {
        self.invoice_id.as_deref()
    }

    /// The version, when set.
    pub fn specification(&self) -> Option<BySquareVersion> {
        self.version
    }

    /// The PAY by square string (version 1.2.0 and deburring when unset).
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a beneficiary the version can't carry or requires, a
    /// field over its limit once transliterated, a name with no ASCII form, or a document
    /// over 65535 bytes.
    pub fn encode(&self) -> Result<String, QrError> {
        let version = self.version.unwrap_or(BySquareVersion::V1_2_0);
        let deburring = self.deburr.unwrap_or(true);
        for payment in &self.payments {
            if payment.beneficiary.is_some() && !version.has_beneficiary_block() {
                return Err(payload(
                    TYPE,
                    "beneficiary",
                    Problem::UnsupportedInVersion(version.semver().to_owned()),
                ));
            }
            if payment.beneficiary.is_none() && version.requires_beneficiary_name() {
                return Err(payload(TYPE, "beneficiary.name", Problem::Required));
            }
            // Deburring can lengthen text ("ß" → "ss") and blank a name with no ASCII form.
            if deburring {
                let beneficiary = payment.beneficiary.as_ref();
                recheck(payment.note.as_deref(), "note", 140)?;
                recheck(
                    beneficiary.map(Beneficiary::name),
                    "beneficiary.name",
                    Beneficiary::MAX_LENGTH,
                )?;
                recheck(
                    beneficiary.and_then(Beneficiary::street),
                    "beneficiary.street",
                    Beneficiary::MAX_LENGTH,
                )?;
                recheck(
                    beneficiary.and_then(Beneficiary::city),
                    "beneficiary.city",
                    Beneficiary::MAX_LENGTH,
                )?;
                if beneficiary.is_some_and(|beneficiary| deburr(&beneficiary.name).is_empty()) {
                    return Err(payload(
                        TYPE,
                        "beneficiary.name",
                        Problem::Unrepresentable("ASCII".to_owned()),
                    ));
                }
            }
        }
        codec::encode(&serialize(self, version, deburring), version)
    }

    /// Parses a PAY by square string back into a document (deburring off).
    ///
    /// # Errors
    ///
    /// [`QrError::BySquareDecode`] naming the failing stage.
    pub fn decode(code: &str) -> Result<Self, QrError> {
        let (version, serialized) = codec::decode(code)?;
        unserialize(&serialized, version)
    }

    /// The serialised, uncompressed data model (tab-separated).
    pub fn serialize(&self) -> String {
        serialize(
            self,
            self.version.unwrap_or(BySquareVersion::V1_2_0),
            self.deburr.unwrap_or(true),
        )
    }
}

fn recheck(value: Option<&str>, field: &str, max: usize) -> Result<(), QrError> {
    if value.is_some_and(|value| deburr(value).chars().count() > max) {
        return Err(payload(TYPE, field, Problem::TooLong(max)));
    }
    Ok(())
}

impl Payload for PayBySquare {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(self.encode()?.into_bytes())
    }

    fn requirements(&self) -> PayloadRequirements {
        PayloadRequirements {
            error_correction: Some(ErrorCorrection::Medium),
            segmentation: Some(Segmentation::Single),
            eci: Some(EciMode::Never),
            locked: vec![LockedOption::Eci, LockedOption::Segmentation],
            ..PayloadRequirements::default()
        }
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.bysquare", &[]))
    }

    fn apply_config(&mut self, config: &crate::QrConfig) {
        self.version = self.version.or(Some(config.bysquare_version));
        self.deburr = self.deburr.or(Some(config.bysquare_deburr));
    }
}

fn date(date: Option<&Date>) -> String {
    date.map_or_default(|date| format!("{:04}{:02}{:02}", date.year(), date.month(), date.day()))
}

fn serialize(document: &PayBySquare, version: BySquareVersion, deburring: bool) -> String {
    let text = |value: Option<&str>, deburrable: bool| match value {
        None => String::new(),
        Some(value) if deburring && deburrable => deburr(value),
        Some(value) => clean_text(value),
    };
    let optional = |value: &Option<String>| value.clone().unwrap_or_default();
    let mut fields = vec![
        text(document.invoice_id.as_deref(), false),
        document.payments.len().to_string(),
    ];
    for payment in &document.payments {
        fields.extend([
            payment.kind.value().to_string(),
            payment.amount.as_ref().map_or_default(amounts::decimal),
            payment.currency.clone(),
            date(payment.due_date.as_ref()),
            optional(&payment.variable_symbol),
            optional(&payment.constant_symbol),
            optional(&payment.specific_symbol),
            text(payment.originators_reference.as_deref(), false),
            text(payment.note.as_deref(), true),
            payment.accounts.len().to_string(),
        ]);
        for account in &payment.accounts {
            fields.push(account.iban.electronic().to_owned());
            fields.push(account.bic.as_ref().map_or_default(|bic| bic.value().to_owned()));
        }
        match &payment.standing_order {
            None => fields.push("0".to_owned()),
            Some(standing) => fields.extend([
                "1".to_owned(),
                standing.day.map_or_default(|day| day.to_string()),
                if standing.months.is_empty() {
                    String::new()
                } else {
                    Month::mask(&standing.months).to_string()
                },
                standing.periodicity.as_str().to_owned(),
                date(standing.last_date.as_ref()),
            ]),
        }
        match &payment.direct_debit {
            None => fields.push("0".to_owned()),
            Some(debit) => fields.extend([
                "1".to_owned(),
                debit.scheme.map_or_default(|scheme| scheme.value().to_string()),
                debit.kind.map_or_default(|kind| kind.value().to_string()),
                optional(&debit.variable_symbol),
                optional(&debit.specific_symbol),
                text(debit.originators_reference.as_deref(), false),
                text(debit.mandate_id.as_deref(), false),
                text(debit.creditor_id.as_deref(), false),
                text(debit.contract_id.as_deref(), false),
                debit.max_amount.as_ref().map_or_default(amounts::decimal),
                date(debit.valid_till.as_ref()),
            ]),
        }
    }
    if version.has_beneficiary_block() {
        for payment in &document.payments {
            let beneficiary = payment.beneficiary.as_ref();
            fields.extend([
                text(beneficiary.map(Beneficiary::name), true),
                text(beneficiary.and_then(Beneficiary::street), true),
                text(beneficiary.and_then(Beneficiary::city), true),
            ]);
        }
    }
    fields.join("\t")
}

/// Reads the tab-separated fields in order.
struct Fields<'a> {
    fields: Vec<&'a str>,
    cursor: usize,
}

impl<'a> Fields<'a> {
    fn next(&mut self) -> Result<&'a str, QrError> {
        let field = self.fields.get(self.cursor).copied().ok_or(BySquareDecode::Fields)?;
        self.cursor += 1;
        Ok(field)
    }

    fn remaining(&self) -> usize {
        self.fields.len() - self.cursor
    }
}

fn nullable(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

/// `^[0-9]{1,9}$` (PCRE's `$` allows a final newline), then the range.
fn integer(value: &str, field: &str, min: i64, max: i64) -> Result<i64, QrError> {
    let digits = php::strip_final_newline(value);
    if !(1..=9).contains(&digits.len()) || !php::is_digits(digits) {
        return Err(BySquareDecode::value(field));
    }
    let number: i64 = digits.parse().map_err(|_| BySquareDecode::value(field))?;
    if !(min..=max).contains(&number) {
        return Err(BySquareDecode::value(field));
    }
    Ok(number)
}

fn flag(value: &str, field: &str) -> Result<bool, QrError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(BySquareDecode::value(field)),
    }
}

/// A strict `Ymd` calendar date.
fn parse_date(value: &str, field: &str) -> Result<Option<Date>, QrError> {
    if value.is_empty() {
        return Ok(None);
    }
    let invalid = || BySquareDecode::value(field);
    if value.len() != 8 || !php::is_digits(value) {
        return Err(invalid());
    }
    let year: i16 = value[..4].parse().map_err(|_| invalid())?;
    let month: i8 = value[4..6].parse().map_err(|_| invalid())?;
    let day: i8 = value[6..].parse().map_err(|_| invalid())?;
    Date::new(year, month, day).map(Some).map_err(|_| invalid())
}

fn money(amount: &str, currency: &str, field: &str) -> Result<Money, QrError> {
    let decimal = php::strip_final_newline(amount);
    let (whole, fraction) = decimal
        .split_once('.')
        .map_or((decimal, None), |(whole, fraction)| (whole, Some(fraction)));
    let shaped = (1..=15).contains(&whole.len()) && php::is_digits(whole) && fraction.is_none_or(php::is_digits) && {
        let code = php::strip_final_newline(currency);
        code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase())
    };
    if !shaped {
        return Err(BySquareDecode::value(field));
    }
    amounts::from_decimal(amount, currency).ok_or_else(|| BySquareDecode::value(field))
}

/// One payment block, awaiting the beneficiary (which comes last). A standing order or direct
/// debit without its extension is refused when the payment is built, after the field count is
/// checked, as in the PHP twin.
struct Pending {
    builder: PaymentBuilder,
    missing: Option<&'static str>,
}

// One field after another in the specification's order; splitting it would scatter the order.
#[allow(clippy::too_many_lines)]
fn read_payment(fields: &mut Fields<'_>) -> Result<Pending, QrError> {
    let kind =
        PaymentType::from_value(integer(fields.next()?, "type", 1, 4)?).ok_or_else(|| BySquareDecode::value("type"))?;
    let (amount, currency) = (fields.next()?, fields.next()?);
    let money_value = if amount.is_empty() {
        None
    } else {
        Some(money(amount, currency, "amount")?)
    };
    let due_date = parse_date(fields.next()?, "dueDate")?;
    let (vs, ks, ss, reference, note) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    let account_count = integer(fields.next()?, "accountsCount", 1, 99)?;
    let mut accounts = Vec::new();
    for _ in 0..account_count {
        let (iban, bic) = (fields.next()?, fields.next()?);
        accounts.push(BankAccount::new(iban, nullable(bic))?);
    }
    let mut standing = None;
    if flag(fields.next()?, "standingOrderExt")? {
        let (day, mask, periodicity, last_date) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let periodicity =
            Periodicity::try_from_value(periodicity).ok_or_else(|| BySquareDecode::value("periodicity"))?;
        let day = if day.is_empty() {
            None
        } else {
            Some(u32::try_from(integer(day, "day", 1, 31)?).unwrap_or(0))
        };
        let months = if mask.is_empty() {
            Vec::new()
        } else {
            Month::from_mask(u32::try_from(integer(mask, "month", 1, 4095)?).unwrap_or(0))
        };
        standing = Some(StandingOrderDetails::new(
            periodicity,
            day,
            months,
            parse_date(last_date, "lastDate")?,
        )?);
    }
    let mut debit = None;
    if flag(fields.next()?, "directDebitExt")? {
        let mut values = Vec::with_capacity(10);
        for _ in 0..10 {
            values.push(fields.next()?);
        }
        let mut details = DirectDebitDetails::new();
        if !values[0].is_empty() {
            details.scheme = Some(
                DirectDebitScheme::from_value(integer(values[0], "directDebitScheme", 0, 1)?)
                    .ok_or_else(|| BySquareDecode::value("directDebitScheme"))?,
            );
        }
        if !values[1].is_empty() {
            details.kind = Some(
                DirectDebitType::from_value(integer(values[1], "directDebitType", 0, 1)?)
                    .ok_or_else(|| BySquareDecode::value("directDebitType"))?,
            );
        }
        details.variable_symbol = nullable(values[2]).map(str::to_owned);
        details.specific_symbol = nullable(values[3]).map(str::to_owned);
        details.originators_reference = nullable(values[4]).map(str::to_owned);
        details.mandate_id = nullable(values[5]).map(str::to_owned);
        details.creditor_id = nullable(values[6]).map(str::to_owned);
        details.contract_id = nullable(values[7]).map(str::to_owned);
        if !values[8].is_empty() {
            details.max_amount = Some(money(values[8], currency, "maxAmount")?);
        }
        details.valid_till = parse_date(values[9], "validTill")?;
        debit = Some(details.check()?);
    }
    let mut builder = match kind {
        PaymentType::PaymentOrder => Payment::order(money_value, accounts),
        PaymentType::StandingOrder => match standing {
            Some(standing) => Payment::standing_order(standing, money_value, accounts),
            None => {
                return Ok(Pending {
                    builder: Payment::order(None, Vec::new()),
                    missing: Some("standingOrderExt"),
                });
            }
        },
        PaymentType::DirectDebit => match debit {
            Some(debit) => Payment::direct_debit(debit, money_value, accounts),
            None => {
                return Ok(Pending {
                    builder: Payment::order(None, Vec::new()),
                    missing: Some("directDebitExt"),
                });
            }
        },
    };
    builder.variable_symbol = nullable(vs).map(str::to_owned);
    builder.constant_symbol = nullable(ks).map(str::to_owned);
    builder.specific_symbol = nullable(ss).map(str::to_owned);
    builder.originators_reference = nullable(reference).map(str::to_owned);
    builder.note = nullable(note).map(str::to_owned);
    builder.currency = nullable(currency).map(str::to_owned);
    builder.due_date = due_date;
    Ok(Pending { builder, missing: None })
}

fn unserialize(serialized: &str, version: BySquareVersion) -> Result<PayBySquare, QrError> {
    let as_value = |error: QrError| match error {
        QrError::InvalidPayload(invalid) => BySquareDecode::value(invalid.field),
        other => other,
    };
    let mut fields = Fields {
        fields: serialized.split('\t').collect(),
        cursor: 0,
    };
    let invoice_id = nullable(fields.next()?).map(str::to_owned);
    let count = usize::try_from(integer(fields.next()?, "paymentsCount", 1, 99)?).unwrap_or(0);
    let mut parsed = Vec::with_capacity(count);
    for _ in 0..count {
        parsed.push(read_payment(&mut fields).map_err(as_value)?);
    }
    let mut beneficiaries: Vec<Option<Beneficiary>> = vec![None; count];
    // 1.0.0 predates the beneficiary block, but encoders in circulation write it for every
    // version: accept it when exactly one name/street/city triple per payment follows.
    if version.has_beneficiary_block() || fields.remaining() == 3 * count {
        for beneficiary in &mut beneficiaries {
            let (name, street, city) = (fields.next()?, fields.next()?, fields.next()?);
            // A blank name is "no beneficiary": older encoders wrote a deburred-away name as a space.
            if !php::trim(name).is_empty() {
                *beneficiary = Some(Beneficiary::new(name, nullable(street), nullable(city)).map_err(as_value)?);
            }
        }
    }
    if fields.remaining() != 0 {
        return Err(BySquareDecode::Fields.into());
    }
    let mut payments = Vec::with_capacity(count);
    for (pending, beneficiary) in parsed.into_iter().zip(beneficiaries.iter()) {
        if let Some(field) = pending.missing {
            return Err(BySquareDecode::value(field));
        }
        let mut builder = pending.builder;
        builder.beneficiary.clone_from(beneficiary);
        payments.push(builder.build().map_err(as_value)?);
    }
    let version = if !version.has_beneficiary_block() && beneficiaries.iter().any(Option::is_some) {
        BySquareVersion::V1_1_0
    } else {
        version
    };
    Ok(PayBySquare::new(payments, invoice_id.as_deref())
        .map_err(as_value)?
        .version(version)
        .deburr(false))
}

/// The PAY by square framing: CRC-32 ‖ data, LZMA-compressed behind a 4-byte header, in
/// base32hex.
mod codec {
    use super::{BySquareDecode, BySquareVersion, Problem, QrError, TYPE, lzma, payload, php};

    /// The longest checked data, in bytes.
    const MAX_LENGTH: usize = 65_535;

    /// The V40-L alphanumeric capacity: nothing longer can come from a QR code.
    const MAX_ENCODED_LENGTH: usize = 4296;

    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";

    fn crc32(data: &[u8]) -> [u8; 4] {
        crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC).checksum(data).to_le_bytes()
    }

    pub(super) fn encode(serialized: &str, version: BySquareVersion) -> Result<String, QrError> {
        let mut checked = crc32(serialized.as_bytes()).to_vec();
        checked.extend_from_slice(serialized.as_bytes());
        let length = u16::try_from(checked.len()).map_err(|_| {
            payload(
                TYPE,
                "payload",
                Problem::PayloadTooLong {
                    bytes: checked.len(),
                    limit: MAX_LENGTH,
                },
            )
        })?;
        let mut frame = vec![version.number(), 0];
        frame.extend_from_slice(&length.to_le_bytes());
        frame.extend(lzma::encode(&checked));
        Ok(base32hex_encode(&frame))
    }

    pub(super) fn decode(code: &str) -> Result<(BySquareVersion, String), QrError> {
        if code.len() > MAX_ENCODED_LENGTH {
            return Err(BySquareDecode::Base32Hex.into());
        }
        let bytes = base32hex_decode(code)?;
        let [first, second, low, high, ..] = bytes[..] else {
            return Err(BySquareDecode::Header.into());
        };
        let version = BySquareVersion::from_number(first & 0x0F);
        let Some(version) = version.filter(|_| first >> 4 == 0 && second >> 4 == 0) else {
            return Err(BySquareDecode::Header.into());
        };
        let length = usize::from(low) | (usize::from(high) << 8);
        if length < 4 {
            return Err(BySquareDecode::Length.into());
        }
        let checked = lzma::decode(&bytes[4..], length)?;
        let (crc, serialized) = checked.split_at(4);
        if crc32(serialized) != crc {
            return Err(BySquareDecode::Crc.into());
        }
        let serialized = String::from_utf8(serialized.to_vec()).map_err(|_| BySquareDecode::Fields)?;
        Ok((version, serialized))
    }

    /// RFC 4648 base32hex, MSB first, the last group zero-padded, no `=` padding.
    pub(super) fn base32hex_encode(bytes: &[u8]) -> String {
        let mut output = String::with_capacity(bytes.len().div_ceil(5) * 8);
        let (mut buffer, mut bits) = (0u32, 0u32);
        for &byte in bytes {
            buffer = (buffer << 8) | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                output.push(char::from(ALPHABET[((buffer >> bits) & 0x1F) as usize]));
            }
        }
        if bits > 0 {
            output.push(char::from(ALPHABET[((buffer << (5 - bits)) & 0x1F) as usize]));
        }
        output
    }

    /// Case-insensitive; `=` padding is ignored and trailing sub-byte bits are dropped.
    fn base32hex_decode(text: &str) -> Result<Vec<u8>, QrError> {
        let text = php::trim(text).to_ascii_uppercase();
        let text = text.trim_end_matches('=');
        if text.is_empty() {
            return Err(BySquareDecode::Base32Hex.into());
        }
        let mut bytes = Vec::with_capacity(text.len() * 5 / 8);
        let (mut buffer, mut bits) = (0u32, 0u32);
        for character in text.bytes() {
            let value = ALPHABET
                .iter()
                .position(|&symbol| symbol == character)
                .ok_or(BySquareDecode::Base32Hex)?;
            buffer = ((buffer << 5) | u32::try_from(value).unwrap_or(0)) & 0xFFFF;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                bytes.push(u8::try_from((buffer >> bits) & 0xFF).unwrap_or(0));
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> serde_json::Value {
        let path = format!("{}/tests/goldens/contract/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn deburring_matches_php() {
        let fixture = golden("deburr");
        let cases = fixture["cases"].as_array().unwrap();
        for case in cases {
            let input = case["input"].as_str().unwrap();
            assert_eq!(deburr(input), case["deburred"].as_str().unwrap(), "{input:?}");
        }
        assert_eq!(cases.len(), 18);
    }

    #[test]
    fn base32hex_round_trips() {
        assert_eq!(codec::base32hex_encode(b""), "");
        assert_eq!(codec::base32hex_encode(b"f"), "CO");
        assert_eq!(codec::base32hex_encode(b"foobar"), "CPNMUOJ1E8");
    }

    #[test]
    fn parses_dates_strictly() {
        assert!(parse_date("20240229", "d").unwrap().is_some());
        assert!(parse_date("20260230", "d").is_err());
        assert!(parse_date("2026023", "d").is_err());
    }
}
