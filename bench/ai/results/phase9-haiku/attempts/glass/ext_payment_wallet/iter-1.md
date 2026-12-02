```glass path=src/methods.gls
use std.json

/// How a customer pays. In JSON the variant name is stored under the key "method".
pub enum PaymentMethod {
    Card(last4: String, network: String) as "card",
    BankTransfer(iban: String) as "bank_transfer",
    Wallet(provider: String, account: String) as "wallet",
}

/// The JSON name of the method: "card", "bank_transfer" or "wallet".
pub fn method_name(method: PaymentMethod) -> String {
    match method {
        PaymentMethod.Card(..) => "card",
        PaymentMethod.BankTransfer(..) => "bank_transfer",
        PaymentMethod.Wallet(..) => "wallet",
    }
}

/// Checks the method's fields; the error is a message for people.
pub fn validate(method: PaymentMethod) -> Result[(), String] {
    match method {
        PaymentMethod.Card(last4, network) => {
            if last4.len() != 4 || !last4.chars().all(fn(c) => c.is_digit()) {
                return Err("card last4 must be 4 digits")
            }
            if !["visa", "mastercard", "amex"].contains(network) {
                return Err("unknown card network `${network}`")
            }
            Ok(())
        },
        PaymentMethod.BankTransfer(iban) => {
            if !valid_iban(iban) {
                return Err("invalid IBAN")
            }
            Ok(())
        },
        PaymentMethod.Wallet(provider, account) => {
            if provider.len() == 0 || !provider.chars().all(fn(c) => c >= 'a' && c <= 'z') {
                return Err("invalid wallet provider `${provider}`")
            }
            if account.len() == 0 || account.chars().any(fn(c) => c.is_whitespace()) {
                return Err("invalid wallet account")
            }
            Ok(())
        },
    }
}

/// Decodes and validates a method from JSON such as
/// {"method": "card", "last4": "4242", "network": "visa"}.
/// The error is "invalid JSON: ..." when the text isn't such an object, else the `validate` message.
pub fn decode_method(text: String) -> Result[PaymentMethod, String] {
    let method: PaymentMethod = json.decode(text: text, tag: "method")
        .map_err(fn(e) => "invalid JSON: ${e}")?
    validate(method)?
    Ok(method)
}

/// Encodes a method as compact JSON in the form `decode_method` reads.
pub fn encode_method(method: PaymentMethod) -> String {
    json.encode(value: method, tag: "method")
}

fn valid_iban(iban: String) -> Bool {
    let cs = iban.chars()
    if cs.len() < 15 || cs.len() > 34 {
        return false
    }
    if !(is_upper(cs[0]) && is_upper(cs[1]) && cs[2].is_digit() && cs[3].is_digit()) {
        return false
    }
    cs.all(fn(c) => is_upper(c) || c.is_digit())
}

fn is_upper(c: Char) -> Bool {
    c >= 'A' && c <= 'Z'
}
```

```glass path=src/fees.gls
use methods.{PaymentMethod}

/// The processing fee in cents for charging `amount_cents` to `method`.
/// Card: 2.9% of the amount (3.5% for amex), rounded half up, plus 30 cents.
/// Bank transfer: 0.8% of the amount, rounded half up, at most 500 cents.
/// Wallet: 1.5% of the amount, rounded half up, at least 10 cents.
pub fn fee_cents(method: PaymentMethod, amount_cents: Int) -> Int
    requires amount_cents >= 0
{
    match method {
        PaymentMethod.Card(network, ..) => {
            let basis_points = if network == "amex" { 350 } else { 290 }
            percent_half_up(amount_cents: amount_cents, basis_points: basis_points) + 30
        },
        PaymentMethod.BankTransfer(..) => {
            percent_half_up(amount_cents: amount_cents, basis_points: 80).min(500)
        },
        PaymentMethod.Wallet(..) => {
            percent_half_up(amount_cents: amount_cents, basis_points: 150).max(10)
        },
    }
}

/// `amount_cents * basis_points / 10000`, rounded to the nearest cent, halves up.
fn percent_half_up(amount_cents: Int, basis_points: Int) -> Int {
    (amount_cents * basis_points + 5000) / 10000
}
```

```glass path=src/display.gls
use methods.{PaymentMethod}

/// Replaces every character except the first `keep_start` and the last `keep_end` with `*`.
/// A text no longer than `keep_start + keep_end` is masked completely.
pub fn mask(text: String, keep_start: Int, keep_end: Int) -> String {
    let n = text.len()
    if n <= keep_start + keep_end {
        return "*".repeat(n)
    }
    let head = text.slice(start: 0, end: keep_start)
    let tail = text.slice(start: n - keep_end, end: n)
    head + "*".repeat(n - keep_start - keep_end) + tail
}

/// Masks a wallet account: "jane@example.com" becomes "j***@example.com",
/// and an account without a leading-part `@` keeps only its last 4 characters.
fn mask_account(account: String) -> String {
    match account.index_of("@") {
        Some(i) if i > 0 => {
            let n = account.len()
            let local = if i == 1 {
                "*"
            } else {
                account.slice(start: 0, end: 1) + "*".repeat(i - 1)
            }
            local + account.slice(start: i, end: n)
        },
        _ => mask(text: account, keep_start: 0, keep_end: 4),
    }
}

/// A masked description for receipts: "VISA ****4242" or "bank DE89**************3000".
pub fn label(method: PaymentMethod) -> String {
    match method {
        PaymentMethod.Card(last4, network) => "${network.to_upper()} ****${last4}",
        PaymentMethod.BankTransfer(iban) => "bank ${mask(iban, keep_start: 4, keep_end: 4)}",
        PaymentMethod.Wallet(provider, account) => "${provider} wallet ${mask_account(account)}",
    }
}
```
