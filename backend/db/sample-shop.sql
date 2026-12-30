-- Sample shop items and ticket prices for trying checkout on a developer's
-- computer only. Never run against the live database.
INSERT INTO products (id, slug, name, description, price_cents, active, stock) VALUES
  ('01940000-0000-7000-8000-000000000101', 'lba-hoodie', 'LBA hoodie', 'Black hoodie with the gold LBA shield.', 4500, true, 25),
  ('01940000-0000-7000-8000-000000000102', 'bomb-dogs-tee', 'Bomb Dogs T-shirt', 'Blue tee with the Bomb Dogs logo.', 2000, true, NULL),
  ('01940000-0000-7000-8000-000000000103', 'water-bottle', 'Water bottle', 'Steel bottle, keeps drinks cold.', 1200, true, 3)
ON CONFLICT (id) DO NOTHING;

INSERT INTO ticket_inventory (game_id, capacity, available, max_per_order, price_cents) VALUES
  ('01940000-0000-7000-8000-000000000030', 150, 150, 8, 1000),
  ('01940000-0000-7000-8000-000000000031', 150, 150, 8, 1000)
ON CONFLICT (game_id) DO NOTHING;
