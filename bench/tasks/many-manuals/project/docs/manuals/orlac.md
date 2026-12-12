# Orlac: owner's manual

Revision C5

Thank you for choosing the Orlac. It measures temperature and humidity and sends both by radio to
a receiver. Most of them are sold to schools and museums, which is why the case has no visible
screws.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is eight bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent
with the most significant byte first.

Byte 0 is always 0x9F, which tells our units from others on the same band.

Byte 1 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. 0xFF in this field means that the humidity could not be measured.

Byte 4 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 2 is a set of flags for our service staff.

Byte 3 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. 0xFE in this field means that the temperature could not be measured.

The two bytes from byte 5 on hold the battery's voltage as an unsigned 16-bit number, in
millivolts. When there is no battery voltage to report, the field holds 0xFFFF.

The last byte is a checksum: a CRC-8 of every byte before it, with polynomial 0x07, initial value
0x00, most significant bit first and no final exclusive or.

## Care

Once a year, brush the dust off the slots. There is nothing to adjust inside and opening the case
ends the warranty.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.

## Corrections to this manual

The battery's voltage is sent with its least significant byte first, unlike the other numbers of
the frame.
