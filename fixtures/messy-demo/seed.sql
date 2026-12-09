INSERT INTO customers VALUES
    (1, '示例客户一', 'active', '2026-01-01'),
    (2, '示例客户二', 'active', '2026-01-02');

INSERT INTO orders VALUES
    (101, 1, 100.00, 'paid', '2026-01-03'),
    (102, 2, 200.00, 'paid', '2026-01-04');

INSERT INTO order_refunds VALUES
    (201, 1, 20.00, 'done', '2026-01-05');

INSERT INTO customer_snapshot VALUES
    (301, 1, 80.00, '虚构快照');
