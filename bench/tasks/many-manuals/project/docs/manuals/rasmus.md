# Rasmus: owner's manual

Revision E2

Thank you for choosing the Rasmus. It measures temperature and humidity and sends both by radio to
a receiver. It was designed for cold stores, where a probe is expected to work for years without
being touched.

## Where to put it

Leave a hand's width of free air on every side. Inside a cabinet the unit works, but it will
follow the cabinet and not the room.

## Power

A single CR123 cell powers the unit. Change it when the receiver warns of it; nothing is lost,
because the unit keeps no history.

## Radio

Frames go out every two minutes with a little jitter, so that neighbours do not keep talking over
each other.

## The frame

A frame is ten bytes long. The first byte of a frame is byte 0. Numbers of two bytes are sent with
the most significant byte first.

Byte 0 is always 0x73, which tells our units from others on the same band.

Bytes 7 and 8 hold the temperature as a signed 16-bit number, in tenths of a degree Celsius.
0x8000 in this field means that the temperature could not be measured.

Byte 6 is a set of flags for our service staff.

Byte 1 holds the relative humidity as a share of 255: the value divided by 255 is the fraction of
saturation. When there is no humidity to report, the field holds 0xFF.

Byte 2 counts the frames sent and goes back to zero after 255. A receiver can use it to notice
lost frames.

Byte 5 holds the battery's voltage in tenths of a volt. When there is no battery voltage to
report, the field holds 0x00.

The two bytes from byte 3 on carry the last digits of the serial number, the same that is printed
under the rear cover.

The last byte is a checksum: chosen so that the sum of every byte before it and the checksum
itself is a multiple of 256.

## Care

Store spare units without their cells. The probe ages whether it is used or not, so replace it
after eight years.

## Warranty and disposal

The warranty covers two years from the date of purchase. It does not cover units that were
painted, drilled or dropped in water.

## Corrections to this manual

One of the service flags does matter to a receiver. When bit 1 of the flags is set (bit 0 being
the least significant), the humidity probe has failed and the humidity in that frame must be taken
as missing, whatever its field says.
