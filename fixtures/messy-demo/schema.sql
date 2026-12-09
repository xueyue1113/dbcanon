PRAGMA foreign_keys = ON;

CREATE TABLE customers (
    cust_id INTEGER PRIMARY KEY,
    cust_name TEXT NOT NULL,
    status TEXT,
    created_at TEXT
);

CREATE TABLE orders (
    order_id INTEGER PRIMARY KEY,
    customer_no INTEGER NOT NULL,
    amount REAL NOT NULL,
    status TEXT,
    created_at TEXT
);

CREATE TABLE order_refunds (
    refund_id INTEGER PRIMARY KEY,
    kh_id INTEGER NOT NULL,
    amount REAL NOT NULL,
    status TEXT,
    created_at TEXT
);

CREATE TABLE customer_snapshot (
    snapshot_id INTEGER PRIMARY KEY,
    cust_id INTEGER NOT NULL,
    amount REAL,
    remark TEXT
);

CREATE VIEW v_monthly_sales AS
SELECT customer_no, SUM(amount) AS sales_amount
FROM orders
GROUP BY customer_no;

CREATE VIEW v_refund_sales AS
SELECT kh_id, SUM(amount) AS sales_amount
FROM order_refunds
GROUP BY kh_id;
