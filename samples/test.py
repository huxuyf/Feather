def fib(n: int) -> int:
    """返回第 n 个斐波那契数。"""
    if n <= 1:
        return n
    a, b = 0, 1
    for _ in range(2, n + 1):
        a, b = b, a + b
    return b


class Greeter:
    def __init__(self, name: str) -> None:
        self.name = name

    def greet(self) -> str:
        # 中英混排测试：Hello, 世界
        return f"Hello, {self.name}! 当前 fib(10) = {fib(10)}"


if __name__ == "__main__":
    print(Greeter("Feather").greet())
