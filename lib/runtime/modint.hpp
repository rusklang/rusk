template<std::int64_t Modulus> struct RuskModInt {
    std::int64_t value;

    static RuskModInt from(__int128 number, Loc loc) {
        if constexpr (Modulus > 1) {
            const auto remainder = number % Modulus;
            return {static_cast<std::int64_t>(remainder < 0 ? remainder + Modulus : remainder)};
        }
        fail(loc, "ModInt modulus must be greater than one");
    }
};
