import ctypes
import struct
from unicorn import UcError
from unicorn.unicorn_py3.unicorn import uclib, uc

SLOT_SIZE = 16384
NUM_SLOTS = 256


class ActiveSlots(set):
    def __init__(self, owner, *args, **kwargs):
        self.owner = owner
        self.valid_count = 0
        super().__init__(*args, **kwargs)
        self.valid_count = sum(1 for s in self if self.owner._slot_valid(s))

    def add(self, slot):
        if slot not in self:
            super().add(slot)
            if self.owner._slot_valid(slot):
                self.valid_count += 1

    def discard(self, slot):
        if slot in self:
            super().discard(slot)
            if self.owner._slot_valid(slot):
                self.valid_count -= 1

    def remove(self, slot):
        self.discard(slot)


def install_fast_mem(obj):
    u = obj.u
    uch = u._uch
    buf = ctypes.create_string_buffer(SLOT_SIZE * NUM_SLOTS)
    char_ptr = ctypes.POINTER(ctypes.c_char)
    base = ctypes.addressof(buf)
    refs = [ctypes.cast(base + i * SLOT_SIZE, char_ptr) for i in range(NUM_SLOTS)]
    mv = memoryview(buf).cast("B")
    views4 = [mv[i * SLOT_SIZE : i * SLOT_SIZE + 4] for i in range(NUM_SLOTS)]
    views8 = [mv[i * SLOT_SIZE : i * SLOT_SIZE + 8] for i in range(NUM_SLOTS)]
    unpack_u32 = struct.Struct("<I").unpack_from
    cursor = [0]
    read_c = uclib.uc_mem_read
    ok = uc.UC_ERR_OK

    def fast_mem_read(address, size):
        if size <= 0:
            return bytearray()
        if size <= SLOT_SIZE:
            idx = cursor[0] & (NUM_SLOTS - 1)
            cursor[0] = idx + 1
            status = read_c(uch, address, refs[idx], size)
            if status != ok:
                raise UcError(status, address, size)
            off = idx * SLOT_SIZE
            return bytearray(mv[off : off + size])
        data = ctypes.create_string_buffer(size)
        status = read_c(uch, address, data, size)
        if status != ok:
            raise UcError(status, address, size)
        return bytearray(data)

    def fast_r32(a):
        idx = cursor[0] & (NUM_SLOTS - 1)
        cursor[0] = idx + 1
        status = read_c(uch, a, refs[idx], 4)
        if status != ok:
            raise UcError(status, a, 4)
        return unpack_u32(views4[idx], 0)[0]

    def fast_i64(a):
        idx = cursor[0] & (NUM_SLOTS - 1)
        cursor[0] = idx + 1
        status = read_c(uch, a, refs[idx], 8)
        if status != ok:
            raise UcError(status, a, 8)
        return int.from_bytes(views8[idx], "little", signed=True)

    u.mem_read = fast_mem_read
    obj.r32 = fast_r32
    obj.i64 = fast_i64
