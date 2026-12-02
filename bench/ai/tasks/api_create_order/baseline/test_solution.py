import os

from solution import NewOrder, OrderError, OrderLine, PlacedOrder, place_order

BASE_URL = os.environ["BENCH_MOCK_URL"]


def plain_order():
    return NewOrder(customer_id="c-7", lines=[OrderLine(sku="A-1", quantity=2), OrderLine(sku="B-9", quantity=1)], gift_note=None)


def error_of(token, order):
    try:
        value = place_order(BASE_URL, token, order)
    except OrderError as e:
        return e
    raise AssertionError(f"place_order returned {value!r} instead of raising")


def test_places_an_order():
    got = place_order(base_url=BASE_URL, token="good-token", order=plain_order())
    assert got == PlacedOrder(order_id="o-1001", status="pending", total_cents=4200)


def test_sends_the_gift_note():
    order = NewOrder(customer_id="c-8", lines=[OrderLine(sku="GIFT-BOX", quantity=1)], gift_note="Happy birthday, Ada!")
    got = place_order(base_url=BASE_URL, token="good-token", order=order)
    assert got == PlacedOrder(order_id="o-1002", status="paid", total_cents=1999)


def test_a_wrong_token_is_unauthorized():
    assert error_of("expired-token", plain_order()).kind == "unauthorized"


def test_validation_errors_carry_the_shops_reason():
    zero = NewOrder(customer_id="c-7", lines=[OrderLine(sku="A-1", quantity=0)], gift_note=None)
    e = error_of("good-token", zero)
    assert (e.kind, e.reason) == ("rejected", "quantity must be positive")
    empty = NewOrder(customer_id="c-9", lines=[], gift_note=None)
    e = error_of("good-token", empty)
    assert (e.kind, e.reason) == ("rejected", "an order needs at least one line")


def test_other_statuses_are_reported_with_their_code():
    order = NewOrder(customer_id="c-500", lines=[OrderLine(sku="A-1", quantity=1)], gift_note=None)
    e = error_of("good-token", order)
    assert (e.kind, e.code) == ("status", 500)


def test_a_malformed_201_body_is_bad_json():
    order = NewOrder(customer_id="c-garbled", lines=[OrderLine(sku="A-1", quantity=1)], gift_note=None)
    assert error_of("good-token", order).kind == "bad_json"
