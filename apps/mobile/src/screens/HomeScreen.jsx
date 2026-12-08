export function HomeScreen({ viewState, onSelectAsk }) {
  return {
    screen: "HomeScreen",
    title: viewState.title,
    nodesCount: viewState.nodes.length,
    pendingAsksCount: viewState.asks.length,
    topAsk: viewState.asks[0] ?? null,
    onSelectAsk,
  };
}
