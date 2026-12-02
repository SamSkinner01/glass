class FulfillmentError(Exception):
    """Why a command can't be applied. `kind` says which error it is; the other attributes are
    set as listed and stay None otherwise:

      FulfillmentError("duplicate_product", sku=...)
      FulfillmentError("unknown_product", sku=...)
      FulfillmentError("duplicate_warehouse", code=...)
      FulfillmentError("duplicate_priority", priority=..., code=...)
      FulfillmentError("unknown_warehouse", code=...)
      FulfillmentError("duplicate_order", order=...)
      FulfillmentError("discontinued", sku=...)
    """

    def __init__(self, kind: str, sku: str | None = None, code: str | None = None,
                 priority: int | None = None, order: str | None = None):
        super().__init__(kind, sku, code, priority, order)
        self.kind = kind
        self.sku = sku
        self.code = code
        self.priority = priority
        self.order = order


def explain(error: FulfillmentError) -> str:
    """A message for people:
      duplicate_product    "product `A-100` already exists"
      unknown_product      "unknown product `A-100`"
      duplicate_warehouse  "warehouse `EAST` already exists"
      duplicate_priority   "priority 1 is already used by `EAST`"
      unknown_warehouse    "unknown warehouse `EAST`"
      duplicate_order      "order `O-1` already exists"
      discontinued         "product `A-100` is discontinued"
    """
    match error.kind:
        case "duplicate_product":
            return f"product `{error.sku}` already exists"
        case "unknown_product":
            return f"unknown product `{error.sku}`"
        case "duplicate_warehouse":
            return f"warehouse `{error.code}` already exists"
        case "duplicate_priority":
            return f"priority {error.priority} is already used by `{error.code}`"
        case "unknown_warehouse":
            return f"unknown warehouse `{error.code}`"
        case "duplicate_order":
            return f"order `{error.order}` already exists"
        case "discontinued":
            return f"product `{error.sku}` is discontinued"
    raise ValueError(f"unknown FulfillmentError kind {error.kind!r}")
