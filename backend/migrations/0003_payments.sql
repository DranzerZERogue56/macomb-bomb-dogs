-- Phase 4: orders, holds, Stripe messages and the payment ledger (design §7, C7–C9, D5, D6).
-- Every money rule is checked here as well as in Rust, so bad data is blocked twice.

CREATE TYPE order_status AS ENUM ('pending', 'paid', 'expired', 'needs_review');
CREATE TYPE line_kind AS ENUM ('product', 'ticket', 'registration_fee', 'donation');
CREATE TYPE hold_status AS ENUM ('active', 'converted', 'released');
CREATE TYPE ledger_kind AS ENUM ('payment', 'refund');

-- ---------- orders ----------

-- An order always belongs to the signed-in account that made it. There is no
-- "buy for someone else" field anywhere.
CREATE TABLE orders (
  id                     uuid PRIMARY KEY,
  account_id             uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  status                 order_status NOT NULL DEFAULT 'pending',
  -- Stripe can't charge under 50 cents or over $999,999.99.
  total_cents            bigint NOT NULL CHECK (total_cents BETWEEN 50 AND 99999999),
  currency               text NOT NULL DEFAULT 'usd' CHECK (currency = 'usd'),
  -- goes up by one each time a new Stripe page is made (design P3)
  checkout_attempt       integer NOT NULL DEFAULT 1 CHECK (checkout_attempt BETWEEN 1 AND 20),
  -- may be empty: filled in once Stripe's checkout page exists
  stripe_session_id      text UNIQUE CHECK (length(stripe_session_id) BETWEEN 1 AND 255),
  -- may be empty: filled in when paid
  stripe_payment_intent  text UNIQUE CHECK (length(stripe_payment_intent) BETWEEN 1 AND 255),
  holds_expire_at        timestamptz NOT NULL,
  -- may be empty: only set when paid
  paid_at                timestamptz,
  -- may be empty: only set when something needs a person to look
  review_reason          text CHECK (length(review_reason) BETWEEN 1 AND 200),
  created_at             timestamptz NOT NULL DEFAULT now(),
  updated_at             timestamptz NOT NULL DEFAULT now(),
  CHECK ((status = 'paid') = (paid_at IS NOT NULL)),
  CHECK ((status = 'needs_review') = (review_reason IS NOT NULL))
);
CREATE TRIGGER orders_updated BEFORE UPDATE ON orders
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE INDEX orders_account ON orders (account_id, created_at DESC);
CREATE INDEX orders_pending ON orders (holds_expire_at) WHERE status = 'pending';

-- Status only moves forward, and paid or flagged orders never change (design C9, D6).
-- Mirrors domain::order::OrderStatus::can_move.
CREATE FUNCTION orders_check_move() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status IN ('paid', 'needs_review') THEN
    RAISE EXCEPTION 'order % is final and cannot change', OLD.id USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.account_id <> OLD.account_id OR NEW.total_cents <> OLD.total_cents
     OR NEW.currency <> OLD.currency OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'an order''s owner and total never change' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.status <> OLD.status AND NOT (
       (OLD.status = 'pending' AND NEW.status IN ('paid', 'expired', 'needs_review'))
    OR (OLD.status = 'expired' AND NEW.status IN ('paid', 'needs_review'))
  ) THEN
    RAISE EXCEPTION 'order status cannot move from % to %', OLD.status, NEW.status
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER orders_move BEFORE UPDATE ON orders
  FOR EACH ROW EXECUTE FUNCTION orders_check_move();
CREATE TRIGGER orders_no_delete BEFORE DELETE ON orders
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- ---------- order lines (prices copied at the moment of ordering) ----------

CREATE TABLE order_lines (
  id               uuid PRIMARY KEY,
  order_id         uuid NOT NULL REFERENCES orders ON DELETE RESTRICT,
  line_no          smallint NOT NULL CHECK (line_no BETWEEN 1 AND 10),
  kind             line_kind NOT NULL,
  -- exactly one of these is filled in, matching the kind; donations have none
  product_id       uuid REFERENCES products ON DELETE RESTRICT,
  game_id          uuid REFERENCES games ON DELETE RESTRICT,
  registration_id  uuid REFERENCES registrations ON DELETE RESTRICT,
  name             text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
  -- no zero, no negative: nothing is ever bought for less than a cent
  unit_cents       bigint NOT NULL CHECK (unit_cents BETWEEN 1 AND 99999999),
  qty              integer NOT NULL CHECK (qty BETWEEN 1 AND 50),
  line_cents       bigint NOT NULL CHECK (line_cents BETWEEN 1 AND 99999999),
  created_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (order_id, line_no),
  CHECK (line_cents = unit_cents * qty),
  CHECK ((kind = 'product') = (product_id IS NOT NULL)),
  CHECK ((kind = 'ticket') = (game_id IS NOT NULL)),
  CHECK ((kind = 'registration_fee') = (registration_id IS NOT NULL)),
  CHECK (kind IN ('product', 'ticket') OR qty = 1)
);
CREATE INDEX order_lines_order ON order_lines (order_id);
CREATE INDEX order_lines_registration ON order_lines (registration_id) WHERE registration_id IS NOT NULL;
-- Lines are add-only (design D6).
CREATE TRIGGER order_lines_frozen BEFORE UPDATE OR DELETE ON order_lines
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- At commit, every order's total must equal the sum of its lines, exactly (design D5).
CREATE FUNCTION orders_check_total() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  oid uuid;
  want bigint;
  got bigint;
BEGIN
  IF TG_TABLE_NAME = 'orders' THEN
    oid := NEW.id;
  ELSE
    oid := NEW.order_id;
  END IF;
  SELECT total_cents INTO want FROM orders WHERE id = oid;
  SELECT coalesce(sum(line_cents), 0) INTO got FROM order_lines WHERE order_id = oid;
  IF want IS DISTINCT FROM got THEN
    RAISE EXCEPTION 'order % total % does not equal its lines %', oid, want, got
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER orders_total_matches AFTER INSERT ON orders
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION orders_check_total();
CREATE CONSTRAINT TRIGGER order_lines_total_matches AFTER INSERT ON order_lines
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION orders_check_total();

-- ---------- holds on stock while someone pays (design C8) ----------

CREATE TABLE holds (
  id               uuid PRIMARY KEY,
  order_id         uuid NOT NULL REFERENCES orders ON DELETE RESTRICT,
  kind             line_kind NOT NULL CHECK (kind IN ('product', 'ticket', 'registration_fee')),
  product_id       uuid REFERENCES products ON DELETE RESTRICT,
  game_id          uuid REFERENCES games ON DELETE RESTRICT,
  registration_id  uuid REFERENCES registrations ON DELETE RESTRICT,
  qty              integer NOT NULL CHECK (qty BETWEEN 1 AND 50),
  status           hold_status NOT NULL DEFAULT 'active',
  created_at       timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  CHECK ((kind = 'product') = (product_id IS NOT NULL)),
  CHECK ((kind = 'ticket') = (game_id IS NOT NULL)),
  CHECK ((kind = 'registration_fee') = (registration_id IS NOT NULL))
);
CREATE TRIGGER holds_updated BEFORE UPDATE ON holds
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE INDEX holds_order ON holds (order_id);
-- A sign-up fee can be held or paid by one order at a time, never two (design C7b).
CREATE UNIQUE INDEX holds_one_fee ON holds (registration_id)
  WHERE registration_id IS NOT NULL AND status IN ('active', 'converted');

-- Mirrors domain::order::HoldStatus::can_move.
CREATE FUNCTION holds_check_move() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.order_id <> OLD.order_id OR NEW.kind <> OLD.kind OR NEW.qty <> OLD.qty
     OR NEW.product_id IS DISTINCT FROM OLD.product_id
     OR NEW.game_id IS DISTINCT FROM OLD.game_id
     OR NEW.registration_id IS DISTINCT FROM OLD.registration_id THEN
    RAISE EXCEPTION 'a hold only ever changes status' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.status <> OLD.status AND NOT (
       (OLD.status = 'active'   AND NEW.status IN ('converted', 'released'))
    OR (OLD.status = 'released' AND NEW.status = 'converted')
  ) THEN
    RAISE EXCEPTION 'hold status cannot move from % to %', OLD.status, NEW.status
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER holds_move BEFORE UPDATE ON holds
  FOR EACH ROW EXECUTE FUNCTION holds_check_move();

-- ---------- Stripe's messages, each handled exactly once (design P4) ----------

CREATE TABLE stripe_events (
  id           text PRIMARY KEY CHECK (id ~ '^evt_[A-Za-z0-9_]{1,250}$'),
  type         text NOT NULL CHECK (length(type) BETWEEN 1 AND 100),
  received_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER stripe_events_frozen BEFORE UPDATE OR DELETE ON stripe_events
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- ---------- money history: add-only (design D6) ----------

CREATE TABLE payment_ledger (
  id            uuid PRIMARY KEY,
  order_id      uuid NOT NULL REFERENCES orders ON DELETE RESTRICT,
  kind          ledger_kind NOT NULL,
  -- always positive: a refund is its own row, never a negative payment
  amount_cents  bigint NOT NULL CHECK (amount_cents BETWEEN 1 AND 99999999),
  stripe_ref    text NOT NULL UNIQUE CHECK (length(stripe_ref) BETWEEN 1 AND 255),
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX payment_ledger_order ON payment_ledger (order_id);
CREATE TRIGGER payment_ledger_frozen BEFORE UPDATE OR DELETE ON payment_ledger
  FOR EACH ROW EXECUTE FUNCTION refuse_change();
-- One payment row per order.
CREATE UNIQUE INDEX payment_ledger_one_payment ON payment_ledger (order_id) WHERE kind = 'payment';

-- Refunds can never add up to more than was paid.
CREATE FUNCTION payment_ledger_check_refunds() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  paid bigint;
  refunded bigint;
BEGIN
  IF NEW.kind = 'refund' THEN
    SELECT coalesce(sum(amount_cents) FILTER (WHERE kind = 'payment'), 0),
           coalesce(sum(amount_cents) FILTER (WHERE kind = 'refund'), 0)
      INTO paid, refunded
      FROM payment_ledger WHERE order_id = NEW.order_id;
    IF refunded > paid THEN
      RAISE EXCEPTION 'refunds for order % exceed what was paid', NEW.order_id
        USING ERRCODE = 'check_violation';
    END IF;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER payment_ledger_refunds AFTER INSERT ON payment_ledger
  FOR EACH ROW EXECUTE FUNCTION payment_ledger_check_refunds();

-- ---------- taking and returning stock (design C7a) ----------
-- Buyers can't write to products or ticket_inventory (row security keeps those
-- for admins). These functions are the only way stock moves during checkout:
-- one conditional statement each, so stock can never go below zero, and the
-- price comes back from the same statement that took the stock.

CREATE FUNCTION lba_take_product(p_id uuid, p_qty integer)
RETURNS TABLE (name text, price_cents bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  IF p_qty IS NULL OR p_qty < 1 OR p_qty > 50 THEN
    RAISE EXCEPTION 'quantity must be 1 to 50' USING ERRCODE = 'check_violation';
  END IF;
  RETURN QUERY
    UPDATE products p
       SET stock = CASE WHEN p.stock IS NULL THEN NULL ELSE p.stock - p_qty END
     WHERE p.id = p_id AND p.active AND p.price_cents >= 1
       AND (p.stock IS NULL OR p.stock >= p_qty)
    RETURNING p.name, p.price_cents;
END $$;

CREATE FUNCTION lba_return_product(p_id uuid, p_qty integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  IF p_qty IS NULL OR p_qty < 1 OR p_qty > 50 THEN
    RAISE EXCEPTION 'quantity must be 1 to 50' USING ERRCODE = 'check_violation';
  END IF;
  UPDATE products SET stock = stock + p_qty WHERE id = p_id AND stock IS NOT NULL;
END $$;

-- Tickets: only for games that haven't started, within the game's per-order limit.
CREATE FUNCTION lba_take_tickets(p_game uuid, p_qty integer)
RETURNS TABLE (name text, price_cents bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  IF p_qty IS NULL OR p_qty < 1 OR p_qty > 50 THEN
    RAISE EXCEPTION 'quantity must be 1 to 50' USING ERRCODE = 'check_violation';
  END IF;
  RETURN QUERY
    UPDATE ticket_inventory t
       SET available = t.available - p_qty
      FROM games g
      JOIN teams h ON h.id = g.home_team_id
      LEFT JOIN teams a ON a.id = g.away_team_id
     WHERE t.game_id = p_game AND g.id = t.game_id
       AND g.status = 'scheduled' AND g.starts_at > now()
       AND t.price_cents >= 1
       AND p_qty <= t.max_per_order
       AND t.available >= p_qty
    RETURNING ('Ticket: ' || h.name || ' vs ' || coalesce(a.name, 'TBA') || ', '
               || to_char(g.starts_at AT TIME ZONE 'America/Detroit', 'Mon FMDD, YYYY FMHH12:MI AM'))::text,
              t.price_cents;
END $$;

CREATE FUNCTION lba_return_tickets(p_game uuid, p_qty integer) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  IF p_qty IS NULL OR p_qty < 1 OR p_qty > 50 THEN
    RAISE EXCEPTION 'quantity must be 1 to 50' USING ERRCODE = 'check_violation';
  END IF;
  UPDATE ticket_inventory SET available = least(capacity, available + p_qty) WHERE game_id = p_game;
END $$;

REVOKE ALL ON FUNCTION lba_take_product(uuid, integer), lba_return_product(uuid, integer),
                       lba_take_tickets(uuid, integer), lba_return_tickets(uuid, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_take_product(uuid, integer), lba_return_product(uuid, integer),
                          lba_take_tickets(uuid, integer), lba_return_tickets(uuid, integer) TO lba_app;

-- ---------- jobs ----------

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order'));

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON orders, order_lines, holds, stripe_events, payment_ledger FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON orders, holds TO lba_app;
GRANT SELECT, INSERT ON order_lines, stripe_events, payment_ledger TO lba_app;
GRANT SELECT ON ticket_inventory TO lba_read;
