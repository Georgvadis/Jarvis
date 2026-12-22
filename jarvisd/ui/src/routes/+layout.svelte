<script>
  import App from "#components/App.svelte";
  import "../app.css";
  import "../compass-ui.css";

  let { children } = $props();
</script>

<App {children} />
