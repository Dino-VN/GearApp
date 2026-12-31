// The part of libdbus that belongs to the processor. Each distribution keeps it in another folder, and Blood takes only some of
// them, so this one is used everywhere: it is the same on all 64-bit Linux.
#ifndef DBUS_ARCH_DEPS_H
#define DBUS_ARCH_DEPS_H
#include <stdarg.h>
#include <dbus/dbus-macros.h>

DBUS_BEGIN_DECLS
#define DBUS_HAVE_INT64 1
_DBUS_GNUC_EXTENSION typedef long dbus_int64_t;
_DBUS_GNUC_EXTENSION typedef unsigned long dbus_uint64_t;
#define DBUS_INT64_MODIFIER "l"
#define DBUS_INT64_CONSTANT(val)  (_DBUS_GNUC_EXTENSION (val##L))
#define DBUS_UINT64_CONSTANT(val) (_DBUS_GNUC_EXTENSION (val##UL))
typedef int dbus_int32_t;
typedef unsigned int dbus_uint32_t;
typedef short dbus_int16_t;
typedef unsigned short dbus_uint16_t;
#define DBUS_SIZEOF_VOID_P 8

#define DBUS_MAJOR_VERSION 1
#define DBUS_MINOR_VERSION 12
#define DBUS_MICRO_VERSION 0
#define DBUS_VERSION_STRING "1.12.0"
#define DBUS_VERSION ((1 << 16) | (12 << 8) | (0))
DBUS_END_DECLS
#endif
