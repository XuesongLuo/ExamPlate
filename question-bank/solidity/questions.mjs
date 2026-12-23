import assert from 'node:assert/strict'
const rows=['题号 课程 题型 题干 选项A 选项B 选项C 选项D 参考答案 分值 解析 代码形式 语言 版本说明 初始代码 输入说明 输出说明 公开样例'.split(' ')]
const rub=['题号 评分项编号 名称 满分 给分说明 来源'.split(' ')]
function group(type,points,body){
 for(const line of body.trim().split('\n')){
 const [q,a,e,...opts]=line.split('|')
 assert.equal(opts.length,['单选','多选'].includes(type)?4:0)
 rows.push(['SOL-B'+String(rows.length).padStart(3,'0'),'Solidity',type,q,...(opts.length?opts:Array(4).fill(null)),a,points,e,...Array(7).fill(null)])
 }}
group('单选',2,`
合约用 uint8 存储人数，最多能直接表示多少人？|C|无符号 8 位整数的取值范围是 0 到 255。|127|128|255|256
外部账户甲调用合约 B，B 通过普通外部调用执行 C.f()。在 C.f 内，msg.sender 是谁？|B|每次普通外部调用都会以直接调用者作为消息发送者。|甲|B|C|区块提议者
uint256 n = 17，表达式 n / 5 的结果是什么？|A|无符号整数除法舍弃小数部分。|3|3.4|4|2
函数需要读取状态变量 total，且不修改任何状态。应使用哪个状态可变性关键字来表达这一约束？|D|view 允许读取状态。pure 连读取该变量也不允许。|pure|payable|external|view
mapping(address => bool) public joined 中从未写过的地址对应什么值？|B|映射对未写入的键返回值类型的默认值。|true|false|null|读取时回滚
动态存储数组 initially 依次包含 4、7、9。执行 initially.pop() 后，最后一个元素是什么？|A|pop 移除末尾的 9 并缩短数组。|7|9|0|4
哪个声明能让外部账户直接按下标查询数组元素，又无需手写查询函数？|C|public 数组的自动 getter 接受下标并返回对应元素。|uint[] private a|uint[] internal a|uint[] public a|uint[] external a
给定 mapping(address => mapping(uint => uint)) marks，怎样把地址 u 的第 3 门课成绩改为 90？|D|先按外层的地址取出内层映射，再按课程编号写入。|marks[3][u] = 90;|marks[u,3] = 90;|marks(u,3) = 90;|marks[u][3] = 90;
基类 Base 的 virtual 函数 f() 返回 4。Child 仅继承 Base，重写 f() 并返回 super.f() + 3。调用 Child 实例的 f() 得到什么？|A|super.f() 在此处调用 Base 的实现，结果为 4 加 3。|7|4|3|递归直到回滚
Solidity 0.8.30 中，uint8 x = 255 后在普通检查模式下执行 x += 1，会发生什么？|C|运行时加法超出 uint8 范围，触发算术检查。|得到 0|得到 256|当前调用回滚|保持 255 并继续执行
某函数只需读取外部传入的 uint[]，希望直接使用只读输入区。参数应指定哪个数据位置？|B|calldata 中的输入不能就地修改。|storage|calldata|memory|stack
枚举 enum Stage { Draft, Open, Closed } 的状态变量未显式初始化，初始成员是哪个？|D|枚举默认取序号为零的成员。|Open|Closed|无成员|Draft
在 Solidity 0.8.30 的 interface ISize 中，哪个声明正确描述一个只读的无参查询函数？|B|接口函数必须声明为 external 且没有函数体。view 允许读取状态。|function size() public view returns (uint);|function size() external view returns (uint);|function size() internal view returns (uint);|function size() external view returns (uint) { return 0; }
基类中已实现的普通 public 函数要允许派生合约重写，基类函数应加什么关键字？|C|virtual 允许重写，派生实现使用 override。|override|immutable|virtual|indexed
已知地址 target 对应的合约实现了 ISize，接口声明了 size()。在另一个合约中，如何通过接口查询其大小？|C|先把地址转换为接口类型，再调用实例方法。|ISize.size(target)|target.size()|ISize(target).size()|new ISize(target).size()
Base 的构造函数接收一个 uint 参数。派生合约 Child 需要把部署参数 n 传给 Base。哪种写法正确？|D|在派生构造函数签名后指定基类构造参数。|constructor(uint n) { Base(n); }|constructor(uint n) is Base(n) {}|constructor(uint n) { super(n); }|constructor(uint n) Base(n) {}
`)
group('多选',4,`
哪些操作会修改合约的持久状态？设 count 和 ids 分别为状态计数器和动态存储数组，操作均成功。|A,C|写入状态变量或改变存储数组会改变持久数据。局部计算和查询不会。|count += 1|读取 ids.length|ids.push(8)|计算局部变量 n 的平方
关于 Solidity 0.8.30 中的函数可见性，哪些说法正确？|B,C,D|private 限定在定义合约内。internal 对派生合约可见。public 支持内外两种调用。|派生合约可直接调用基类 private 函数|派生合约可直接调用基类 internal 函数|public 函数可由外部调用|public 函数可在本合约中按名称内部调用
在 Solidity 0.8.30 中，哪些内容可以直接写在 interface 的花括号内？|A,D|接口可以声明外部函数及自定义类型，不能持有状态变量或声明构造函数。|function get(uint id) external view returns (uint);|uint public total;|constructor();|struct Item { uint id; }
某积分系统用 mapping(address => uint) 保存积分。哪些做法能满足相应需求？|B,D|映射不维护键列表，零积分也可能属于已注册用户。应单独保存注册信息。|用映射的 length 获取用户数|用额外的布尔映射标记注册状态|用积分等于零证明从未注册|注册时另存不重复的地址数组以供遍历
Base 定义了已实现的 function f() public pure virtual returns (uint)。Child 仅继承 Base。哪些做法合法？|A,B,D|继承时可沿用原实现。重写要标记 override，且不能将 public 缩小为 internal。|直接沿用 f，无需重新声明|以相同签名并加 override 重写 f|重写时将 public 改成 internal|在重写的 f 中调用 super.f()
uint[] storage 的状态数组 a 原为 [2,5]，依次执行 delete a[0] 和 a.push(8)。最终哪些表达式成立？|A,C,D|delete 将指定位置清零，追加后数组为 [0,5,8]。|a.length == 3|a[0] == 5|a[1] == 5|a[2] == 8
`)
group('判断',2,`
固定长度状态数组 uint[3] a 可以通过 a.push(4) 变成长度为 4 的数组。|错|固定数组的长度由类型确定，不能用 push 扩容。
mapping(uint => uint[]) lists 的 lists[2] 和 lists[3] 指向同一个动态数组。|错|不同键对应独立数组，给其中一个追加元素不会改变另一个的长度。
对 mapping(address => uint) m 执行 delete m[u] 后，读取 m[u] 得到 0。|对|删除操作把指定键对应的值恢复为 uint 的默认值。
在 Solidity 0.8.30 中，合约可以用 public 函数实现接口中签名相同的 external 函数，其他修饰符保持兼容。|对|public 函数也支持外部调用，能满足接口的外部可见性要求。
派生合约可以直接按名称读取基类声明的 private 状态变量。|错|private 成员只在声明它的合约内部可见。派生合约可通过基类提供的可访问函数间接读取。
在 Solidity 0.8.30 中，具体合约声明继承某个接口后，即使有接口函数尚未实现，也可以正常编译并部署。|错|缺少实现时必须声明为抽象合约，抽象合约不能直接部署。
若局部变量 uint[] storage b 指向状态数组 a，执行 b.push(1) 也会改变 a。|对|局部 storage 引用和原数组指向相同存储位置。
函数可以通过 returns (uint, bool) 一次返回两个不同类型的值。|对|返回值列表支持多项，调用方可用元组接收。
`)
group('填空',3,`
补全派生合约声明 contract Child ____ Base {}。已知 Base 是无参构造的普通合约，只填关键字。|is|is 后列出要继承的基类或接口。
补全按地址保存积分的声明 ____(address => uint) public points;，只填类型关键字。|mapping|映射声明将键类型写在箭头左侧，值类型写在右侧。
接口中声明 function total() ____ view returns (uint);，只填可见性关键字。|external|接口函数使用 external 可见性。
补全动态内存数组分配语句 uint[] memory a = ____ uint[](3);，填一个关键字。|new|new 按指定长度创建内存数组。
`)
group('简答',8,`
成绩系统用 mapping(address => uint) 保存成绩，零分也是合法成绩。怎样区分缺考和实考零分？说明写入、查询和一次能验证设计的测试。|另设 recorded 布尔映射。录入时同步写分并置真，查询时返回是否录入及分数。给甲录入零分，乙无记录，应分别得到 (true,0) 和 (false,0)。|说明默认值歧义、设计存在标记、读写一致、对照测试各 2 分。接受等价结构体方案。
学生名单用 address[] users 保存，另有 mapping(address => bool) seen。怎样追加新地址并拒绝重复地址？说明为何保留两种结构，并写出依次添加甲、乙、甲后三次调用的结果及最终名单。|数组保存加入顺序，映射用来查重。若 seen[u] 为真则回滚，否则置真并把 u 追加到数组。前两次成功，第三次回滚，最终名单为 [甲,乙]。|数组用途、映射用途、先检查再更新两处数据、调用结果与最终顺序各 2 分。
`)
function task(q,code,input,output,example,criteria){
 const id='SOL-B'+String(rows.length).padStart(3,'0')
 const source='// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20;\n'+code
 const ref=source.replaceAll('        // TODO\n','')
 const template=source.replace(/\/\/ TODO\n[^]*?\n    }/g,'// TODO\n    }')
   .replace(/ is Base\w+, I\w+ \{/, ' { // TODO: 补写继承声明')
   .replaceAll(' override returns',' returns')
 assert.equal(template.match(/\/\/ TODO\n/g)?.length,2)
 rows.push([id,'Solidity','编程',q+' 保留模板中的合约名和公开接口，提交完整源码。',null,null,null,null,ref,25,criteria.map(c=>c[1]).join('。'),'独立编程','Solidity','0.8.30',template,input,output,example])
 criteria.forEach(([name,guide],i)=>rub.push([id,'R'+(i+1),name,5,guide,'人工']))
}
task('不重复的编号表。实现 add 和 size。任意 uint 编号（含 0）首次加入时按顺序追加到 ids，并标记 seen。重复编号须回滚。size 返回当前编号总数。',`contract Registry {
    uint[] public ids;
    mapping(uint => bool) public seen;
    function add(uint id) external {
        // TODO
        require(!seen[id]);
        seen[id] = true;
        ids.push(id);
    }
    function size() external view returns (uint) {
        // TODO
        return ids.length;
    }
}`,'依次调用 add，编号无需连续','查询 ids(i)、seen(id) 和 size()','加入 8、0 后，ids(1) 为 0，size() 为 2。再加入 8 回滚。',[['声明与接口','保留数组、映射和函数签名，可编译'],['追加顺序','加入 8、0 后下标 0 和 1 分别对应 8 和 0'],['标记','已加入的编号为真，未加入的编号为假'],['查重','重复加入 0 回滚，原顺序和长度不变'],['长度','空表返回 0，每次成功追加后长度加一']])
task('分组记录。实现 append 和 size。用 mapping 为每个组号保存独立的动态数组，每组最多 3 项，可重复且允许 0。追加到已满的组须回滚。size 返回指定组的元素数。',`contract Groups {
    mapping(uint => uint[]) public items;
    function append(uint group, uint value) external {
        // TODO
        require(items[group].length < 3);
        items[group].push(value);
    }
    function size(uint group) external view returns (uint) {
        // TODO
        return items[group].length;
    }
}`,'group 为组号，value 为待追加的值','查询 items(group, index) 和 size(group)','先后调用 append(4,7)、append(4,0)，此时 items(4,1) 为 0，size(5) 为 0。',[['声明与接口','使用映射保存各组数组，接口可编译'],['顺序与重复','先后写入 7、0、7，按下标读取顺序正确'],['分组','向组 5 追加不改变组 4 的已有记录'],['限额','第四项回滚，原三项不变，其他未满组仍可追加'],['长度','未使用组返回 0，已使用组返回各自长度']])
task('加分规则。保留 IScore 和 BaseScore。让 BonusScore 继承 BaseScore 并实现 IScore。重写 calc，调用 super.calc 取得基础分，再加 5，最高为 100。实现 passed，按加分后的分数是否达到 60 返回布尔值。',`interface IScore {
    function passed(uint n) external pure returns (bool);
}
contract BaseScore {
    function calc(uint n) public pure virtual returns (uint) {
        require(n <= 100);
        return n;
    }
}
contract BonusScore is BaseScore, IScore {
    function calc(uint n) public pure override returns (uint) {
        // TODO
        uint base = super.calc(n);
        return base > 95 ? 100 : base + 5;
    }
    function passed(uint n) external pure override returns (bool) {
        // TODO
        return calc(n) >= 60;
    }
}`,'n 为原始分，超过 100 时两个函数都须回滚','calc 返回调整分，passed 返回是否及格','calc(98) 返回 100，passed(55) 返回 true。',[['继承关系','保留基类和接口，派生合约可编译部署'],['重写','使用 override 重写 calc 并调用 super.calc'],['分数边界','0 得 5，95 和 100 均得 100'],['接口实现','经 IScore 调用，54 不及格，55 及格'],['输入检查','两个入口传入 101 均回滚']])
task('包裹计费。保留 IFee 和 BaseFee。让 ParcelFee 继承 BaseFee 并实现 IFee。重写 cost，调用 super.cost 取得基础费用，数量达到 5 件时减免 2 个单位。实现 affordable，判断预算能否覆盖优惠后的费用，刚好够也返回真。',`interface IFee {
    function affordable(uint n, uint budget) external pure returns (bool);
}
contract BaseFee {
    function cost(uint n) public pure virtual returns (uint) {
        require(n >= 1 && n <= 20);
        return n * 3;
    }
}
contract ParcelFee is BaseFee, IFee {
    function cost(uint n) public pure override returns (uint) {
        // TODO
        uint base = super.cost(n);
        return n >= 5 ? base - 2 : base;
    }
    function affordable(uint n, uint budget) external pure override returns (bool) {
        // TODO
        return cost(n) <= budget;
    }
}`,'n 为件数，范围 1 至 20，越界时两个函数都须回滚。budget 为预算','cost 返回费用，affordable 返回预算是否足够','cost(4) 返回 12，affordable(5,13) 返回 true。',[['继承关系','保留基类和接口，派生合约可编译部署'],['重写','使用 override 重写 cost 并调用 super.cost'],['优惠边界','4、5、20 件费用分别为 12、13、58'],['接口实现','经 IFee 查询 5 件，预算 12 不够，13 刚好够'],['输入检查','两个入口传入件数 0 或 21 均回滚']])
export {rows,rub}
