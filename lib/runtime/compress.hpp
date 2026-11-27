template<class T> struct RuskCompress {
    Obj<RuskVec<T>> values;
};

template<class T, class Less>
std::size_t rusk_compress_boundary(const RuskVec<T>& values, const Obj<T>& key, bool upper, Less less) {
    const auto position = upper
        ? std::upper_bound(values.begin(), values.end(), key, less)
        : std::lower_bound(values.begin(), values.end(), key, less);
    return static_cast<std::size_t>(position - values.begin());
}
