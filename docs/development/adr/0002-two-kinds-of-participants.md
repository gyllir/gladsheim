# A seat is answered by a fresh client or by a running session

A fresh client starts without memory, so its opinion is independent and it
receives the whole visible history each time. A running session remembers, so
it receives only what others added and brings context no prompt could carry.
Both answer from the same kind of seat, because the owner should be able to
switch between them in the middle of a room. Every rule about history has to
handle both cases.
