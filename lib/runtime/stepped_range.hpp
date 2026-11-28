struct RuskSteppedRange {
    std::int64_t first = 0;
    std::int64_t last = 0;
    std::int64_t step = 1;
    bool empty = true;
};

struct RuskSteppedRangeIter {
    RuskSteppedRange remaining;
};

inline RuskSteppedRange rusk_make_stepped_range(const RuskRange& source, std::int64_t step, Loc loc) {
    if (step <= 0) fail(loc, "step_by requires a positive step");
    if (source.start >= source.end) return {};

    // The distance between two Int endpoints can exceed the Int maximum.
    const __int128 distance = static_cast<__int128>(source.end) - source.start - 1;
    const auto last = static_cast<std::int64_t>(source.start + distance / step * step);
    return {source.start, last, step, false};
}

inline std::int64_t rusk_stepped_range_next(const Obj<RuskSteppedRangeIter>& iterator, Loc loc) {
    auto& remaining = iterator->remaining;
    if (remaining.empty) fail(loc, "iterator exhausted");

    const auto value = remaining.first;
    if (value == remaining.last) remaining.empty = true;
    else remaining.first += remaining.step;
    return value;
}
