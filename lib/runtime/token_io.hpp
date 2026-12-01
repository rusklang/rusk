
inline std::string read_token(Loc loc) {
    while (ascii_space(rusk_peek())) rusk_get();
    if (rusk_peek() == std::char_traits<char>::eof()) fail(loc, "unexpected end of input");
    std::string token;
    while (rusk_peek() != std::char_traits<char>::eof() && !ascii_space(rusk_peek())) token.push_back(static_cast<char>(rusk_get()));
    return token;
}
inline void require_ascii(const std::string& text, Loc loc) {
    for (unsigned char c : text) if (c > 127) fail(loc, "non-ASCII input");
}

template<class T> Obj<T> read_value(Loc loc);
template<> inline Obj<std::int64_t> read_value(Loc loc) {
    auto token=read_token(loc); const char* first=token.data(); const char* last=first+token.size();
    if(first!=last && *first=='+') { ++first; if(first==last || *first<'0'||*first>'9') fail(loc,"invalid integer input"); }
    std::int64_t n=0; auto result=std::from_chars(first,last,n);
    if(result.ec!=std::errc{}||result.ptr!=last) fail(loc,"invalid or out of range integer input");
    return make_obj<std::int64_t>(n);
}
template<> inline Obj<std::string> read_value(Loc loc) { auto s=read_token(loc); require_ascii(s,loc); return make_obj<std::string>(s); }
template<> inline Obj<char> read_value(Loc loc) {
    while (ascii_space(rusk_peek())) {
        rusk_get();
    }
    int c = rusk_get();
    if (c < 0 || c > 127) fail(loc, "invalid character input");
    return make_obj<char>(static_cast<char>(c));
}
template<> inline Obj<bool> read_value(Loc loc) {
    auto token = read_token(loc);
    if (token == "Yes" || token == "true" || token == "1") return make_obj<bool>(true);
    if (token == "No" || token == "false" || token == "0") return make_obj<bool>(false);
    fail(loc, "invalid boolean input");
}
