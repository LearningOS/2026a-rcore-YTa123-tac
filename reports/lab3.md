# 实验三：进程管理

## 实验总结

在 ch5 中移植并适配了 `sys_get_time`、`sys_mmap`、`sys_munmap`；实现了 `sys_spawn` 创建子进程并维护父子关系、`sys_set_priority` 设置优先级，以及基于 `pass`/`stride` 的 stride 调度器；为每个进程保存初始优先级 16 和对应步长。官方检查器 15/15 通过，stride 公平性测试的 `max/min` 小于 1.5。

## 问答作业

### 1. 8 位 stride 溢出

p1.stride = 255，p2.stride = 250，二者 pass = 10。p2 执行一个时间片后，其 stride 按 8 位无符号数计算为：

```text
(250 + 10) mod 256 = 4
```

此时若直接使用无符号比较，p2.stride = 4 小于 p1.stride = 255，因此下一次仍然会调度 p2，而不是理论上的 p1。原因是 stride 在 8 位存储下发生了溢出回绕，数值顺序不再等价于真实的累计运行长度顺序；需要使用能感知回绕的比较器（或使用更大的整数类型并处理溢出）。

### 2. 优先级 >= 2 时 STRIDE_MAX - STRIDE_MIN <= BigStride / 2 的说明

设进程 i 的步长为 `pass_i = BigStride / priority_i`。因为 `priority_i >= 2`，所以每个进程每次被调度后 stride 的增加量至多为 `BigStride / 2`（向下取整后仍满足）。

不考虑溢出时，假设调度前所有可运行进程的 stride 都位于当前最小值 `m` 之上，且最大值与最小值之差不超过 `BigStride / 2`。调度器总是选择 stride 最小的进程；该进程执行后，其 stride 变为 `m + pass <= m + BigStride / 2`。其他进程的 stride 没有被减小，且原来都不小于 `m`。因此调度后所有 stride 仍落在 `[m, m + BigStride / 2]` 区间内，最大值与最小值之差仍不超过 `BigStride / 2`。初始时所有 stride 为 0，满足条件，由归纳可得结论成立。直观上，优先级 >= 2 保证了单次增量不会超过 BigStride 的一半，从而避免一个进程一次跳跃后与其他进程拉开超过半圈的差距。

### 3. 考虑溢出时的 Stride 比较器

假设 `BigStride` 与实现中使用的常量一致，且两个 Stride 不相等。比较时不能直接使用普通 `u64` 大小关系，而应判断二者的距离是否超过 `BigStride / 2`；若超过，则说明发生了回绕，大小关系需要反转：

```rust
use core::cmp::Ordering;

const BIG_STRIDE: u64 = 1 << 40; // 与调度器实现保持一致

struct Stride(u64);

impl PartialOrd for Stride {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self.0 == other.0 {
            Some(Ordering::Equal)
        } else if self.0 < other.0 {
            if other.0 - self.0 <= BIG_STRIDE / 2 {
                Some(Ordering::Less)
            } else {
                Some(Ordering::Greater)
            }
        } else if self.0 - other.0 <= BIG_STRIDE / 2 {
            Some(Ordering::Greater)
        } else {
            Some(Ordering::Less)
        }
    }
}

impl PartialEq for Stride {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}
```

例如使用 8 位 stride、BigStride = 255 时：

- `125` 与 `255` 的差为 130，大于 `255 / 2`，因此比较器认为跨越了回绕边界，`125 < 255` 为 false；
- `129` 与 `255` 的差为 126，不超过 `255 / 2`，因此 `129 < 255` 为 true。

这正好符合题目给出的提示。这样 `BinaryHeap<Stride>` 在 stride 发生回绕时仍能弹出真正最小的进程。

## 荣誉准则

1. 在完成本次实验的过程（含此前学习的过程）中，我未与其他人就与本次实验相关的内容进行交流。
2. 除课程提供的 rCore-Tutorial-Guide、rCore-Tutorial-Book-v3、仓库自带的测试用例与检查器、Rust 官方文档之外，我在代码实现和报告整理过程中使用了 AI 编程助手（DeepSeek Harness）辅助分析、生成实现和文档。除上述内容外，我没有参考其他资料。
3. 我独立完成了本次实验除以上方面之外的所有工作，包括代码与文档。我清楚地知道，从以上方面获得的信息在一定程度上降低了实验难度，可能会影响起评分。
4. 我从未使用过他人的代码，不管是原封不动地复制，还是经过了某些等价转换。我未曾也不会向他人（含此后各届同学）复制或公开我的实验代码，我有义务妥善保管好它们。我提交至本实验的评测系统的代码，均无意于破坏或妨碍任何计算机系统的正常运转。我清楚地知道，以上情况均为本课程纪律所禁止，若违反，对应的实验成绩将按“-100”分计。
