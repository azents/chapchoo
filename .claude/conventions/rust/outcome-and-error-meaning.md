---
title: "Distinguish rejection, absence and failure; keep unverifiable effects as failure evidence, not a separate outcome."
---

# Outcome and error meaning

- Use the owning contract's expected outcomes; `Result` is normal recoverable failure transport.
- Convert only the specifically handled absence/rejection. Preserve other causes for the handling boundary.
- A mutation whose success cannot be verified has failed its contract. Preserve evidence of possible effects without treating failure as proof of non-execution or permission to repeat it.

## Bad

```rust
let found = store.lookup(id).await.ok();
```

## Good

```rust
match store.lookup(id).await {
    Ok(value) => Ok(Some(value)),
    Err(StoreError::NotFound) => Ok(None),
    Err(cause) => Err(cause),
}
```

Reference: [C-GOOD-ERR](https://rust-lang.github.io/api-guidelines/interoperability.html).
