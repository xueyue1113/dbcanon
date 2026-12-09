SELECT customer_no, SUM(amount) AS sales_amount
FROM orders
WHERE status = 'paid'
GROUP BY customer_no;
