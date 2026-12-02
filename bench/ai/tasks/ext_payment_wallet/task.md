# Add wallet payments to the receipt printer

The package below reads a JSON array of charges from standard input and prints a receipt with the processing fee of each charge. It is split across five modules:

- `src/methods.gls`: the `PaymentMethod` enum, which is stored in JSON with its variant name under the key `"method"`, plus `method_name(method: PaymentMethod) -> String`, `validate(method: PaymentMethod) -> Result[(), String]`, `decode_method(text: String) -> Result[PaymentMethod, String]` and `encode_method(method: PaymentMethod) -> String`.
- `src/fees.gls`: `fee_cents(method: PaymentMethod, amount_cents: Int) -> Int`.
- `src/display.gls`: `mask(text: String, keep_start: Int, keep_end: Int) -> String` and `label(method: PaymentMethod) -> String`.
- `src/receipt.gls`: `Charge`, `dollars`, `receipt_line` and `receipt`.
- `src/main.gls`: the entry point.

Add a third payment method: a wallet such as PayPal or Venmo, identified by a provider and an account.

## What to change

1. Add the variant `Wallet(provider: String, account: String)` to `PaymentMethod`, with the JSON name `"wallet"`, so that `{"method": "wallet", "provider": "paypal", "account": "jane@example.com"}` decodes to `PaymentMethod.Wallet(provider: "paypal", account: "jane@example.com")` and `encode_method` writes it back in a form `decode_method` reads. `method_name` returns `"wallet"` for it.
2. `validate` checks a wallet, in this order, and returns exactly:
   - ``Err("invalid wallet provider `P`")`` (with the provider as given, even when empty) unless the provider is non-empty and made only of the lowercase ASCII letters `a` to `z`.
   - `Err("invalid wallet account")` if the account is empty or contains a whitespace character.

   `decode_method` already runs `validate`, so it returns the same errors.
3. `fee_cents` for a wallet is 1.5% of the amount, rounded to the nearest cent with halves rounded up (150 basis points, the way the other methods round), but at least 10 cents. For example, 1000 gives 15, 1100 gives 17 and 100 gives 10.
4. `label` for a wallet is `"{provider} wallet {account}"` with the account masked:
   - If the account's first `@` is not its first character, split the account at that `@`. Keep the first character of the part before it, replace the rest of that part with `*`, and keep the `@` and everything after it unchanged: `"paypal wallet j***@example.com"`. A one-character part before the `@` becomes `*`.
   - Otherwise keep only the last 4 characters: `"venmo wallet ********4567"`. An account of 4 characters or fewer is masked completely.

   `mask` already does this kind of masking.

Keep every existing behavior and signature as it is. `receipt.gls` and `main.gls` need no change; a wallet charge is printed like any other, for example `paypal wallet j***@example.com: 10.00 + fee 0.15 = 10.15`. The hidden tests call `method_name`, `validate`, `decode_method`, `encode_method`, `fee_cents`, `mask`, `label`, `dollars`, `receipt_line` and `receipt`. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
