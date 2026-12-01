// The fields below follow the Rusk IntLazySegTree declaration. This kernel is
// selected only when none of its callbacks may write through an argument or
// to outside state. Callback arguments and results still use the owning ABI.
template<class Tree, class Operation, class Mapping, class Composition>
struct RuskIntLazySegTreeKernel {
    using Int = std::int64_t;

    Tree& seg;
    Operation operation;
    Mapping mapping;
    Composition composition;
    Loc loc;

    Int add(Int a, Int b) const { return checked_int(static_cast<__int128>(a) + b, loc); }
    Int sub(Int a, Int b) const { return checked_int(static_cast<__int128>(a) - b, loc); }
    Int first_child(Int node) const { return checked_int(static_cast<__int128>(node) * 2, loc); }
    Int midpoint(Int lo, Int hi) const { return rusk_div_int(add(lo, hi), 2, loc); }

    Int size() const { return *seg.field_1; }
    RuskIntArray& values() const { return *seg.field_2; }
    RuskIntArray& tags() const { return *seg.field_3; }
    RuskBitVec& pending() const { return *seg.field_4; }

    void assert_range(Int left, Int right) const {
        if (!(0 <= left && left <= right && right <= *seg.field_0)) {
            fail(loc, "assertion failed");
        }
    }

    template<class Action>
    void apply_range(Int left, Int right, const Action& action) {
        assert_range(left, right);
        if (left < right) update(1, 0, size(), left, right, action);
    }

    Obj<Int> prod(Int left, Int right) {
        assert_range(left, right);
        if (left == right) return make_obj<Int>(*seg.field_5);
        return query(1, 0, size(), left, right);
    }

    void set_at(Int position, Int value) {
        if (!(0 <= position && position < *seg.field_0)) fail(loc, "assertion failed");
        set(1, 0, size(), position, value);
    }

    Int& slot(RuskIntArray& array, Int node) const {
        return array.values[checked_index(array.size(), node, loc)];
    }

    std::size_t pending_index(Int node) const {
        return checked_index(pending().size(), node, loc);
    }

    void apply_node(Int node, const Obj<Int>& action, const Obj<Int>& length) {
        auto previous = make_obj<Int>(slot(values(), node));
        auto result = mapping(seg.field_8, action, previous, length, loc);
        slot(values(), node) = *result;

        if (node >= size()) return;
        if (pending().at(pending_index(node))) {
            auto older = make_obj<Int>(slot(tags(), node));
            auto next = composition(seg.field_9, action, older, loc);
            slot(tags(), node) = *next;
        } else {
            slot(tags(), node) = *action;
            pending().set(pending_index(node), true);
        }
    }

    void push(Int node, Int length) {
        if (node >= size() || !pending().at(pending_index(node))) return;

        auto child_length = make_obj<Int>(rusk_div_int(length, 2, loc));
        Int child = first_child(node);
        apply_node(child, make_obj<Int>(slot(tags(), node)), child_length);
        apply_node(add(child, 1), make_obj<Int>(slot(tags(), node)), child_length);
        slot(tags(), node) = *seg.field_6;
        pending().set(pending_index(node), false);
    }

    void pull(Int node) {
        Int child = first_child(node);
        auto left = make_obj<Int>(slot(values(), child));
        auto right = make_obj<Int>(slot(values(), add(child, 1)));
        auto result = operation(seg.field_7, left, right, loc);
        slot(values(), node) = *result;
    }

    void update(Int node, Int lo, Int hi, Int left, Int right, const Obj<Int>& action) {
        if (right <= lo || hi <= left) return;
        if (left <= lo && hi <= right) {
            apply_node(node, action, make_obj<Int>(sub(hi, lo)));
            return;
        }

        push(node, sub(hi, lo));
        Int middle = midpoint(lo, hi);
        Int child = first_child(node);
        update(child, lo, middle, left, right, action);
        update(add(child, 1), middle, hi, left, right, action);
        pull(node);
    }

    Obj<Int> query(Int node, Int lo, Int hi, Int left, Int right) {
        if (right <= lo || hi <= left) return make_obj<Int>(*seg.field_5);
        if (left <= lo && hi <= right) return make_obj<Int>(slot(values(), node));

        push(node, sub(hi, lo));
        Int middle = midpoint(lo, hi);
        Int child = first_child(node);
        auto a = query(child, lo, middle, left, right);
        auto b = query(add(child, 1), middle, hi, left, right);
        return operation(seg.field_7, a, b, loc);
    }

    void set(Int node, Int lo, Int hi, Int position, Int value) {
        if (sub(hi, lo) == 1) {
            slot(values(), node) = value;
            return;
        }

        push(node, sub(hi, lo));
        Int middle = midpoint(lo, hi);
        Int child = first_child(node);
        if (position < middle) set(child, lo, middle, position, value);
        else set(add(child, 1), middle, hi, position, value);
        pull(node);
    }
};
