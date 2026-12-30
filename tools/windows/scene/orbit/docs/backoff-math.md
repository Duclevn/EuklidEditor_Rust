# Back-off analysis

A failed push is retried after a delay that doubles with every attempt. With base delay $b$ and jitter $\varepsilon$, the delay before attempt $n$ is

$$d_n = b\,2^{n}\left(1 + \varepsilon u_n\right), \qquad u_n \sim \mathrm{Uniform}(0,1)$$

## Expected waiting time

If each attempt fails independently with probability $p$, the expected total delay over $N$ attempts is

$$\mathbb{E}[T] = \sum_{n=0}^{N-1} p^{\,n+1}\, b\, 2^{n}\left(1 + \frac{\varepsilon}{2}\right) = \frac{p\,b\left(1+\tfrac{\varepsilon}{2}\right)\left(1-(2p)^{N}\right)}{1-2p}$$

which stays finite as $N \to \infty$ only when $p < \tfrac12$.

## Latency model

Round-trip latency is close to log-normal. The share of syncs finishing within $x$ ms is

$$F(x) = \frac{1}{2}\left[1 + \operatorname{erf}\!\left(\frac{\ln x - \mu}{\sigma\sqrt{2}}\right)\right]$$

## Merging two edits

With a base version $v$ and two edits $a$ and $b$, a field is taken from

$$m = \begin{cases} a & \text{if } b = v \\ b & \text{if } a = v \\ \operatorname{latest}(a,\,b) & \text{otherwise} \end{cases}$$

| Quantity | Symbol | Value |
|---|---|---|
| Base delay | $b$ | 200 ms |
| Jitter | $\varepsilon$ | 0.2 |
| Failure rate | $p$ | 0.03 |
