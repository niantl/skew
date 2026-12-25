"""V1 stores the address as text and knows nothing about the new column."""
from server import serve

serve(
    insert="INSERT INTO customers (name, address) VALUES (%(name)s, %(address)s) RETURNING id, name, address",
    update="UPDATE customers SET address = %(address)s WHERE id = %(id)s RETURNING id, name, address",
    select="SELECT id, name, address FROM customers WHERE id = %(id)s",
)
