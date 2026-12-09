SELECT kh_id, SUM(amount) AS sales_amount
FROM order_refunds
GROUP BY kh_id;
