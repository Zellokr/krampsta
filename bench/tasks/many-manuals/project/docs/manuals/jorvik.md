# Jorvik: owner's manual

Revision B8

Thank you for choosing the Jorvik. It measures temperature and humidity and sends both by radio to
a receiver. Most of them are sold to schools and museums, which is why the case has no visible
screws.

## Where to put it

Hang the unit at eye height, away from doors, radiators and direct sun. A wall that faces the
outside will read cold in winter.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

In open air the signal reaches some two hundred metres. Indoors, count on two walls. If frames are
lost, turn the unit a quarter turn before moving it.

## The frame

A frame is eight bytes long. In this manual the first byte of a frame is byte 1. Wherever a number
takes two bytes, the low byte comes first.

Byte 1 is always 0x70, which tells our units from others on the same band.

Byte 6 is a set of flags for our service staff.

Byte 3 is reserved. Its value is not specified and may be anything.

Byte 5 holds the relative humidity as a whole percentage. 0xFF in this field means that the
humidity could not be measured.

Byte 2 holds the battery's voltage in tenths of a volt. 0xFF in this field means that the battery
voltage could not be measured.

Byte 7 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 4 holds the temperature in half degrees Celsius, counted up from -40 °C, so that 0 stands for
-40 °C and 80 for 0 °C. When there is no temperature to report, the field holds 0xFE.

The last byte is a checksum: a CRC-8 of every byte before it, with polynomial 0x07, initial value
0x00, most significant bit first and no final exclusive or.

## Care

Wipe the case with a damp cloth. Solvents cloud the membrane, and a clouded membrane makes the
humidity slow to follow the room.

## Warranty and disposal

At the end of its life this product must be taken to a collection point for electronic waste, not
thrown away with the rubbish.
