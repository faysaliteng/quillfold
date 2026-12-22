// Browsers slow down the timers of a page that is not in front. Those of a worker keep going.
onmessage = ({ data: [id, ms] }) => setTimeout(() => postMessage(id), ms);
