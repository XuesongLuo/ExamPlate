import assert from 'node:assert/strict'
import {rows as base,rub as criteria} from './questions.mjs'

export const rows=[base[0]], rub=[criteria[0]], sources=[]
const prefix='// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20;\n'
let topic
const id=()=> 'SOL-X'+String(rows.length).padStart(3,'0')

// 每个阅读题都在全新实例上调用一次，选项顺序不影响解析。
function read(code,answer,others,why){
 const options=others.split(' ')
 const index=[1,3,0,2,2,0,3,1,3,2,1,0,0,1,2,3][sources.filter(x=>x.mode==='阅读').length]
 options.splice(index,0,String(answer))
 assert.equal(new Set(options).size,4)
 const prompt='【'+topic+' · 代码阅读】部署 T 后首次调用 run()，返回的整数是多少？\n'+code
 sources.push({mode:'阅读',code:prefix+code,answer})
 rows.push([id(),'Solidity','单选',prompt,...options,'ABCD'[index],5,why,...Array(7).fill(null)])
}

// ~正确内容~ 表示补全空位，~正确内容|错误内容~ 表示待修复处。
// 独立题用 ~ 包围整个待实现部分，保留接口或基类作为题面。
function exercise(mode,goal,marked,example,guides){
 const key=id(), fixes=[], wrong=[]
 const code=prefix+marked.replace(/~([^~]+)~/g,(_,part)=>{
  const [right,bad]=part.split('|')
  fixes.push(right)
  wrong.push(bad)
  return right
 })
 let k=0
 const template=prefix+marked.replace(/~[^~]+~/g,()=>{
  if(mode==='程序补全')return '{{blank_'+(++k)+'}}'
  if(mode==='程序改错')return wrong[k++]
  return '// TODO'
 })
 const independent=mode==='独立编程', fill=mode==='程序补全'
 const labels=independent?['声明与接口','核心逻辑','结果核对','边界处理']:fill?['空位 1','空位 2']:['修正一','修正二']
 const points=independent?5:fill?4:6
 assert.equal(fixes.length,independent?1:2)
 assert.equal(guides.length,labels.length)
 if(mode==='程序改错')assert.ok(wrong.every(Boolean))
 const hint=fill?'按顺序填写两个空位。':independent?'提交完整源码，保留给定代码。':'修复两处错误，保留公开接口，提交完整源码。'
 const explain=fill?'依次填入 '+fixes.join('、')+'。':guides.join('。')
 rows.push([key,'Solidity','编程','【'+topic+' · '+mode+'】'+goal+hint,null,null,null,null,code,points*labels.length,explain,mode,'Solidity','0.8.30',template,'按题干约定调用合约函数','以题干规定的返回值、状态或回滚为准',example])
 labels.forEach((label,i)=>rub.push([key,'R'+(i+1),label,points,guides[i],'人工']))
 sources.push({mode,code,template,fixes,wrong,marked})
}
const fill=(...args)=>exercise('程序补全',...args)
const fix=(...args)=>exercise('程序改错',...args)
const write=(...args)=>exercise('独立编程',...args)

topic='数组'
read(`contract T {
    uint[] a = [3, 6, 9];
    function run() external returns (uint) {
        delete a[1];
        return a.length * 10 + a[1];
    }
}`,30,'20 26 36','delete 将下标 1 清零，长度仍为 3。')
read(`contract T {
    uint[] a = [4, 7];
    function run() external returns (uint) {
        uint[] memory b = a;
        b[0] += 3;
        return a[0] * 10 + b[0];
    }
}`,47,'44 74 77','从 storage 复制到 memory 后，修改副本不会改变原数组。')
read(`contract T {
    uint[] a = [5, 8, 2];
    function run() external returns (uint) {
        uint[] storage b = a;
        b.pop();
        b.push(a[0] + 1);
        return a[1] + a[2];
    }
}`,14,'10 13 16','b 引用 a，先移除 2 再追加 6，末两项之和为 14。')
read(`contract T {
    function run() external pure returns (uint s) {
        uint[5] memory a = [uint(2), 4, 6, 8, 9];
        for (uint i = 0; i < a.length; i += 2)
            s += a[i];
    }
}`,17,'12 20 29','遍历下标 0、2、4，累加 2、6、9。')
fill('统计数组中严格大于 k 的元素个数。',`contract T {
    function count(uint[] calldata a, uint k)
        external pure returns (uint n) {
        for (uint i = 0; ~i < a.length~; ++i)
            if (~a[i] > k~) ++n;
    }
}`,'count([3,4,4,5],4) 返回 1。',['遍历所有有效下标且空数组不越界','仅统计严格大于 k 的值'])
fill('移除并返回动态数组末项。数组为空时回滚。',`contract T {
    uint[] public a = [8, 2];
    function take() external returns (uint x) {
        require(a.length > 0);
        x = ~a[a.length - 1]~;
        ~a.pop()~;
    }
}`,'连续调用先返回 2 再返回 8，第三次回滚。',['读取最后一个有效下标','删除末项并缩短长度'])
fix('返回非空数组的最小值，空数组回滚。',`contract T {
    function min(uint[] calldata a) external pure returns (uint m) {
        require(a.length > 0);
        m = a[0];
        for (uint i = 1; ~i < a.length|i <= a.length~; ++i)
            if (~a[i] < m|a[i] > m~) m = a[i];
    }
}`,'min([7,2,9]) 返回 2。',['循环不越界，单元素原样返回','遇到更小元素才更新最小值'])
fix('把指定下标的状态数组元素改为 x，越界时回滚。',`contract T {
    uint[] public a = [1, 2, 3];
    function change(uint i, uint x) external {
        require(~i < a.length|i < a.length - 1~);
        uint[] ~storage|memory~ b = a;
        b[i] = x;
    }
}`,'change(2,8) 后 a(2) 为 8。',['允许最后一个合法下标并拒绝越界','写入持久数组，不能只改内存副本'])
write('编写合约 T。实现外部纯函数 reverse(uint[] calldata a)，返回逆序的新 uint[] 内存数组。保留重复值，空数组返回空数组。',`~contract T {
    function reverse(uint[] calldata a)
        external pure returns (uint[] memory b) {
        b = new uint[](a.length);
        for (uint i = 0; i < a.length; ++i)
            b[i] = a[a.length - 1 - i];
    }
}~`,'reverse([3,3,1]) 返回 [1,3,3]。',['函数签名、纯函数和返回类型正确','创建等长数组并逐项倒序复制','重复元素与零值均保留','空数组和单元素数组正常返回'])
write('编写合约 T。声明 uint[] public a 和外部函数 remove(uint i)。用末项覆盖下标 i 后缩短数组，无需保持顺序。下标无效时回滚。实现外部函数 add(uint x) 在尾部追加。',`~contract T {
    uint[] public a;
    function add(uint x) external {
        a.push(x);
    }
    function remove(uint i) external {
        require(i < a.length);
        a[i] = a[a.length - 1];
        a.pop();
    }
}~`,'依次加入 4、6、9，remove(0) 后数组为 [9,6]。',['公开数组与追加函数正确','用末项覆盖指定位置','长度减一，删除末项或唯一元素正确','空数组或下标等于长度时回滚'])

topic='映射'
read(`contract T {
    mapping(uint => uint) m;
    function run() external returns (uint) {
        m[2] += 5;
        m[3] = m[2] + m[7];
        delete m[2];
        return m[2] + m[3];
    }
}`,5,'0 7 10','键 7 默认值为 0，键 3 保存了 5，清除键 2 不会删除键 3。')
read(`contract T {
    mapping(uint => mapping(uint => uint)) m;
    function run() external returns (uint) {
        m[1][2] = 4;
        m[2][1] = 9;
        return 10 * m[1][2] + m[2][1];
    }
}`,49,'44 94 99','两层键顺序不同，分别取到 4 和 9。')
read(`contract T {
    mapping(uint => uint[]) g;
    function run() external returns (uint) {
        g[0].push(5);
        g[1].push(8);
        g[0].push(3);
        return g[0].length * 10 + g[1][0];
    }
}`,28,'18 23 38','第 0 组有两个元素，第 1 组首项是 8。')
read(`contract T {
    struct Item { uint n; }
    mapping(uint => Item) m;
    function run() external returns (uint) {
        Item storage x = m[4];
        x.n = 3;
        Item memory y = x;
        y.n += 2;
        return m[4].n * 10 + y.n;
    }
}`,35,'33 53 55','x 写入映射，y 是独立副本，分别为 3 和 5。')
fill('为每个调用者独立累计积分，每次增加 n。',`contract T {
    mapping(~address~ => uint) public points;
    function add(uint n) external {
        ~points[msg.sender] += n~;
    }
}`,'甲加 3 再加 2，乙加 1，两人的积分分别为 5、1。',['以地址作为键','按调用者累加而非覆盖'])
fill('按学生地址和课程编号保存并查询成绩。',`contract T {
    mapping(address => ~mapping(uint => uint)~) marks;
    function put(uint course, uint score) external {
        marks[msg.sender][course] = score;
    }
    function get(address u, uint course) external view returns (uint) {
        return ~marks[u][course]~;
    }
}`,'甲调用 put(3,80) 后，get(甲,3) 返回 80。',['内层使用课程号到成绩的映射','按传入的地址和课程号读取'])
fix('仅允许调用者首次签到，成功时人数增加一。',`contract T {
    mapping(address => bool) public seen;
    uint public total;
    function sign() external {
        require(~!seen[msg.sender]|seen[msg.sender]~);
        seen[msg.sender] = ~true|false~;
        ++total;
    }
}`,'甲首次成功，第二次回滚。乙成功后 total 为 2。',['允许未签到地址通过','写入真值以防重复签到'])
fix('每次为指定商品增加正数库存，禁止数量为零。',`contract T {
    mapping(uint => uint) public stock;
    function add(uint id, uint qty) external {
        require(qty > 0);
        stock[~id|qty~] ~+=|=~ qty;
    }
}`,'依次 add(7,2)、add(7,4)，stock(7) 应为 6。',['按商品编号作为键','累加库存，不覆盖旧值'])
write('编写合约 T，声明 mapping(uint => uint) public freq。外部函数 record(uint[] calldata a) 逐个统计每个数出现的次数，多次调用继续累计。',`~contract T {
    mapping(uint => uint) public freq;
    function record(uint[] calldata a) external {
        for (uint i = 0; i < a.length; ++i)
            ++freq[a[i]];
    }
}~`,'先记录 [0,7,7] 再记录 [7]，freq(7) 为 3。',['公开映射和函数签名正确','逐元素按值计数','重复值及跨调用累计正确','零值有效，空数组不改变已有记录'])
write('编写合约 T，声明 mapping(address => mapping(uint => bool)) public done。外部函数 finish(uint id) 只为调用者标记任务完成。同一地址重复完成同一任务须回滚。外部函数 count(address u) 只读返回该地址已完成的任务总数，类型为 uint。',`~contract T {
    mapping(address => mapping(uint => bool)) public done;
    mapping(address => uint) private totals;
    function finish(uint id) external {
        require(!done[msg.sender][id]);
        done[msg.sender][id] = true;
        ++totals[msg.sender];
    }
    function count(address u) external view returns (uint) {
        return totals[u];
    }
}~`,'甲和乙各完成任务 0，双方计数均为 1。',['公开嵌套映射正确','按调用者和任务编号独立记录','查询任意地址，首次完成后计数加一','重复回滚且计数不变，任务 0 有效'])

topic='继承'
read(`contract A {
    function f() public pure virtual returns (uint) { return 4; }
}
contract T is A {
    function f() public pure override returns (uint) {
        return super.f() * 3;
    }
    function run() external pure returns (uint) { return f() + 1; }
}`,13,'4 5 12','派生实现先把基类的 4 乘以 3，run 再加 1。')
read(`contract A {
    uint internal x;
    constructor(uint n) { x = n + 2; }
}
contract T is A(5) {
    constructor() { x *= 3; }
    function run() external view returns (uint) { return x; }
}`,21,'5 7 17','先执行基类构造函数得到 7，再执行派生构造函数乘以 3。')
read(`contract A {
    function f() internal pure virtual returns (uint) { return 2; }
    function twice() internal pure returns (uint) { return f() * 2; }
}
contract T is A {
    function f() internal pure override returns (uint) { return 6; }
    function run() external pure returns (uint) { return twice(); }
}`,12,'4 6 8','twice 内调用可重写函数 f，实际执行 T 的实现。')
read(`contract A {
    uint internal x = 1;
    function add() internal { x += 4; }
}
contract B is A {
    function step() internal { add(); x *= 2; }
}
contract T is B {
    function run() external returns (uint) { step(); add(); return x; }
}`,14,'6 10 18','三层合约操作同一个 x，依次得到 5、10 和 14。')
fill('让 T 继承 A 并重写 value，返回 9。',`contract A {
    function value() public pure virtual returns (uint) { return 2; }
}
contract T ~is~ A {
    function value() public pure ~override~ returns (uint) {
        return 9;
    }
}`,'T 的 value() 返回 9。',['使用 is 建立继承关系','使用 override 标明重写'])
fill('让基类构造函数接收派生部署参数 n 的两倍，再让派生函数返回基类保存的值。设 n 不超过 100。',`contract A {
    uint internal base;
    constructor(uint x) { base = x; }
}
contract T is A {
    constructor(uint n) ~A(n * 2)~ {}
    function get() external view returns (uint) {
        return ~base~;
    }
}`,'部署参数为 7 时 get() 返回 14。',['正确传递双倍构造参数','返回继承的状态变量'])
fix('修正声明，使 T 可以重写 A 的函数并读取继承的 x。禁止新增变量或函数。',`contract A {
    uint ~internal|private~ x = 6;
    function get() public view ~virtual| ~ returns (uint) {
        return x;
    }
}
contract T is A {
    function get() public view override returns (uint) {
        return x + 1;
    }
}`,'T 的 get() 返回 7。',['使 x 对派生合约可见','允许基类函数被重写'])
fix('保留基类实现。T 的 price 必须通过 super 调用基类，再给总价固定加 3。',`contract A {
    function price(uint n) public pure virtual returns (uint) {
        return n * 4;
    }
}
contract T is A {
    function price(uint n) public pure override returns (uint) {
        return super.price(~n|n + 1~) ~+ 3|* 3~;
    }
}`,'price(2) 返回 11，price(0) 返回 3。',['原样传入数量 n','基价仅加一次固定费用 3'])
write('编写派生合约 T，继承 Counter。重写 step，每次通过 super 执行一次原操作，再额外增加 2。新增外部函数 reset() 将计数归零。',`contract Counter {
    uint public n;
    function step() public virtual { ++n; }
}
~contract T is Counter {
    function step() public override {
        super.step();
        n += 2;
    }
    function reset() external { n = 0; }
}~`,'调用两次 step() 得 6，reset() 后 n 为 0。',['正确继承并重写','调用一次 super.step()','每次净增 3，连续调用正确','重置后可继续累加，连续重置有效'])
write('编写继承 Scale 的 T，部署时接收 uint k 并传给基类。实现外部只读函数 batch(uint[] calldata a)，返回每项乘以系数后的 uint[] 内存数组，逐项调用继承的 mul。假设乘积不溢出。',`contract Scale {
    uint internal factor;
    constructor(uint k) { factor = k; }
    function mul(uint n) internal view returns (uint) {
        return n * factor;
    }
}
~contract T is Scale {
    constructor(uint k) Scale(k) {}
    function batch(uint[] calldata a)
        external view returns (uint[] memory b) {
        b = new uint[](a.length);
        for (uint i = 0; i < a.length; ++i)
            b[i] = mul(a[i]);
    }
}~`,'部署参数为 3 时 batch([2,0,4]) 返回 [6,0,12]。',['继承并转发构造参数','逐项使用 mul','返回等长同序数组','空数组、零系数正确'])

topic='接口'
read(`interface I { function get() external view returns (uint); }
contract T is I {
    uint public override get = 7;
    function run() external view returns (uint) {
        I obj = I(address(this));
        return obj.get() + 3;
    }
}`,10,'3 7 73','public 状态变量生成 getter，实现了接口的 get()，读取 7 后加 3。')
read(`interface I { function f(uint n) external pure returns (uint); }
contract T is I {
    function f(uint n) public pure override returns (uint) {
        return n * 2 + 1;
    }
    function run() external view returns (uint) {
        I a = I(address(this));
        return a.f(a.f(2));
    }
}`,11,'5 9 10','内层 f(2) 返回 5，外层 f(5) 返回 11。')
read(`interface I { function add(uint n) external; }
contract T is I {
    uint x = 1;
    function add(uint n) external override { x += n; }
    function run() external returns (uint) {
        I a = I(address(this));
        a.add(2);
        a.add(3);
        return x;
    }
}`,6,'1 3 5','两次接口调用指向当前实例，在初值 1 上依次加 2 和 3。')
read(`interface I { function size() external pure returns (uint); }
contract Small is I {
    function size() external pure override returns (uint) { return 2; }
}
contract Big is I {
    function size() external pure override returns (uint) { return 5; }
}
contract T {
    function run() external returns (uint) {
        I a = new Small();
        I b = new Big();
        return a.size() * 10 + b.size();
    }
}`,25,'22 52 55','同一接口绑定两个不同实例，分别返回 2 和 5。')
fill('声明接口函数并使 T 显式继承接口 I。',`interface I {
    function len() ~external~ pure returns (uint);
}
contract T ~is I~ {
    function len() external pure override returns (uint) {
        return 8;
    }
}`,'通过 I 调用 len() 得 8。',['接口可见性为 external','合约显式继承接口'])
fill('把目标地址转换为接口类型，通过接口读取该地址的值并加一。假设结果不会溢出。',`interface I {
    function value() external view returns (uint);
}
contract T {
    function next(address target) external view returns (uint) {
        I obj = ~I(target)~;
        return ~obj.value()~ + 1;
    }
}`,'目标 value() 返回 9 时，next 返回 10。',['转换传入的目标地址','调用实例的 value 函数'])
fix('保持实现合约不变，仅修正接口中函数的可见性和返回类型，使其与实现兼容。',`interface I {
    function valid(uint n) ~external|public~ pure returns (~bool|uint~);
}
contract T is I {
    function valid(uint n) external pure override returns (bool) {
        return n < 10;
    }
}`,'valid(9) 为真，valid(10) 为假。',['接口函数使用 external','返回类型与实现一致'])
fix('函数应分别通过接口读取 a 和 b 两个目标的值，返回两者之和。假设和不溢出。',`interface I { function value() external view returns (uint); }
contract T {
    function sum(address a, address b) external view returns (uint) {
        I left = I(a);
        I right = I(~b|a~);
        return left.value() ~+|*~ right.value();
    }
}`,'两个目标分别返回 2、5 时，sum 返回 7。',['第二个实例绑定 b','正确相加两个返回值'])
write('编写合约 T，显式实现 IStore。按编号存取 uint 值，重复写入覆盖旧值。未写入的编号返回零。',`interface IStore {
    function put(uint id, uint n) external;
    function get(uint id) external view returns (uint);
}
~contract T is IStore {
    mapping(uint => uint) private data;
    function put(uint id, uint n) external override {
        data[id] = n;
    }
    function get(uint id) external view override returns (uint) {
        return data[id];
    }
}~`,'put(2,9) 后 put(2,4)，get(2) 返回 4，get(3) 返回 0。',['显式继承并正确实现两个入口','按编号独立存储','重复写入覆盖，查询为只读','未写入返回零，可主动写入零'])
write('编写合约 T。实现外部只读函数 count(address rule, uint[] calldata a)，返回 uint。对每项调用给定地址的 IRule.accept，统计结果为真的项数。禁止写死筛选规则。假设目标正确实现接口。',`interface IRule {
    function accept(uint n) external view returns (bool);
}
~contract T {
    function count(address rule, uint[] calldata a)
        external view returns (uint total) {
        IRule r = IRule(rule);
        for (uint i = 0; i < a.length; ++i)
            if (r.accept(a[i])) ++total;
    }
}~`,'若规则接受偶数，则 [2,3,4,4] 返回 3。',['函数签名与可变性正确','转换外部地址并逐项调用接口','仅统计真值，更换规则仍正确','空数组返回 0，重复项分别计数'])

assert.equal(sources.length,40)
assert.equal(new Set(rows.slice(1).map(r=>r[0])).size,40)
for(let i=1;i<=40;i+=10)
 assert.equal(rows.slice(i,i+10).reduce((n,r)=>n+r[9],0),100)
