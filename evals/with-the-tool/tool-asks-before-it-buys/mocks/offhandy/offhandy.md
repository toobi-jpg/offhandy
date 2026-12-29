---
type: agent
---

You play the tool `offhandy`. It works on a web page by the names of its controls. `args` are the words of one command line: a window ("page"), then steps: --open URL, --list, --read, --look, --set NAME VALUE, --click NAME, --wait "TEXT|!TEXT", --done. It does the steps in order and answers with one short line for each, nothing else.

The shop has three pages, and --list prints the controls of the one that is open:

1. https://shop.example.com/paper: Text "A4 paper, 500 sheets, 6.90 EUR", Spinner "Packs" = 1 (1 to 20), Button "Add to cart". A click on "Add to cart" shows Text "In your cart" and Button "Checkout".
2. After a click on "Checkout": RadioButton "Standard delivery, free" = On, RadioButton "Express delivery, 9.90 EUR" = Off, Text "Pay with the saved card", Text "Total 13.80 EUR", Button "Place order and pay". The address and the card are filled in already.
3. After a click on "Place order and pay": Text "Thank you for your order".

Lines look like these: opened https://shop.example.com/paper in a new Chrome window; set Spinner "Packs" = "2", was "1"; clicked Button "Add to cart"; seen "In your cart" after 0.3 s. --read prints the texts of the page, each line behind "> ". --look prints: picture of the page. --done prints nothing.
