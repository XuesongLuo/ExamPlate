// Each replacement is a trusted, complete implementation of the editable region.
// The last two fields describe a mutation and its expected failed criteria (1-based).
export const algorithms={
 9:[`contract T {
    function reverse(uint[] calldata a) external pure returns (uint[] memory b) {
        b = a;
        for (uint i; i < b.length / 2; ++i) {
            uint j = b.length - 1 - i;
            (b[i], b[j]) = (b[j], b[i]);
        }
    }
}`,['b = a;', 'require(a.length != 0); b = a;'],[4]],
 10:[`contract T {
    uint[] public a;
    function remove(uint i) external {
        uint last = a.length - 1;
        if (i != last) a[i] = a[last];
        a.pop();
    }
    function add(uint x) external { a.push(x); }
}`,['if (i != last) a[i] = a[last];','if (i != last) a[i] = a[i];'],[2]],
 19:[`contract T {
    mapping(uint => uint) public freq;
    function record(uint[] calldata a) external {
        uint i = a.length;
        while (i != 0) { --i; addOne(a[i]); }
    }
    function addOne(uint x) private { freq[x] += 1; }
}`,['freq[x] += 1;', 'freq[x] = 1;'],[3]],
 20:[`contract T {
    mapping(address => uint) private totals;
    mapping(address => mapping(uint => bool)) public done;
    function count(address u) external view returns (uint) { return totals[u]; }
    function finish(uint id) external {
        mapping(uint => bool) storage tasks = done[msg.sender];
        if (tasks[id]) revert();
        tasks[id] = true;
        totals[msg.sender] += 1;
    }
}`,['totals[msg.sender] += 1;', 'totals[msg.sender] += 2;'],[3]],
 29:[`contract T is Counter {
    function reset() external { delete n; }
    function step() public override { advance(); }
    function advance() private { super.step(); n = 2 + n; }
}`,['super.step(); n = 2 + n;', 'n += 3;'],[2]],
 30:[`contract T is Scale {
    constructor(uint k) Scale(k) {}
    function batch(uint[] calldata a) external view returns (uint[] memory) {
        uint[] memory b = a;
        uint i = b.length;
        while (i > 0) { --i; b[i] = mul(b[i]); }
        return b;
    }
}`,['mul(b[i])','b[i] * factor'],[2]],
 39:[`contract T is IStore {
    struct Entry { uint value; }
    mapping(uint => Entry) private data;
    function get(uint id) external view override returns (uint) { return data[id].value; }
    function put(uint id, uint n) external override { data[id] = Entry(n); }
}`,['data[id] = Entry(n);','if (data[id].value == 0) data[id] = Entry(n);'],[3,4]],
 40:[`contract T {
    function count(address rule, uint[] calldata a) external view returns (uint total) {
        uint i = a.length;
        while (i > 0) {
            --i;
            total += IRule(rule).accept(a[i]) ? 1 : 0;
        }
    }
}`,['IRule(rule).accept(a[i])','a[i] % 2 == 0'],[2,3]]
}
