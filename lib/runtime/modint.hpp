template<std::int64_t Modulus> struct RuskModInt {
    std::int64_t value;

    static RuskModInt from(__int128 number, Loc loc) {
        if constexpr (Modulus > 1) {
            const auto remainder = number % Modulus;
            return {static_cast<std::int64_t>(remainder < 0 ? remainder + Modulus : remainder)};
        }
        fail(loc, "ModInt modulus must be greater than one");
    }

    static RuskModInt add(std::int64_t a, std::int64_t b, Loc loc) {
        if constexpr (Modulus > 1) {
            if (is_residue(a) && is_residue(b)) {
                const auto sum = static_cast<std::uint64_t>(a) + static_cast<std::uint64_t>(b);
                const auto modulus = static_cast<std::uint64_t>(Modulus);
                return {static_cast<std::int64_t>(sum < modulus ? sum : sum - modulus)};
            }
        }
        return from(static_cast<__int128>(a) + b, loc);
    }

    static RuskModInt sub(std::int64_t a, std::int64_t b, Loc loc) {
        if constexpr (Modulus > 1) {
            if (is_residue(a) && is_residue(b)) {
                const auto difference = a - b;
                return {difference < 0 ? difference + Modulus : difference};
            }
        }
        return from(static_cast<__int128>(a) - b, loc);
    }

    static RuskModInt mul(std::int64_t a, std::int64_t b, Loc loc) {
        if constexpr (Modulus > 1 && Modulus <= (std::int64_t{1} << 32)) {
            if (is_residue(a) && is_residue(b)) {
                const auto product = static_cast<std::uint64_t>(a) * static_cast<std::uint64_t>(b);
                return {static_cast<std::int64_t>(product % static_cast<std::uint64_t>(Modulus))};
            }
        }
        return from(static_cast<__int128>(a) * b, loc);
    }

private:
    static bool is_residue(std::int64_t value) {
        return static_cast<std::uint64_t>(value) < static_cast<std::uint64_t>(Modulus);
    }
};
