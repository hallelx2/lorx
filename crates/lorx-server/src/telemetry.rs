//! Logs and traces. Pretty logs for a terminal, JSON for production, and OTLP export of the
//! same spans when an endpoint is configured.

use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::{Config, LogFormat};

/// Flushes exported spans when dropped.
pub struct Guard {
    #[cfg(feature = "otel")]
    provider: Option<opentelemetry_sdk::trace::SdkTracerProvider>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        #[cfg(feature = "otel")]
        if let Some(p) = self.provider.take()
            && let Err(e) = p.shutdown()
        {
            eprintln!("lorx: flushing traces failed: {e}");
        }
    }
}

pub fn init(config: &Config) -> anyhow::Result<Guard> {
    let filter = EnvFilter::try_new(&config.log.filter)?;
    let fmt = match config.log.format {
        LogFormat::Json => tracing_subscriber::fmt::layer()
            .json()
            .with_current_span(true)
            .boxed(),
        LogFormat::Pretty => tracing_subscriber::fmt::layer().compact().boxed(),
    };

    #[cfg(feature = "otel")]
    {
        let (otel, provider) = match &config.otlp_endpoint {
            Some(endpoint) => {
                use opentelemetry::trace::TracerProvider as _;
                use opentelemetry_otlp::WithExportConfig as _;
                let exporter = opentelemetry_otlp::SpanExporter::builder()
                    .with_tonic()
                    .with_endpoint(endpoint)
                    .build()?;
                let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
                    .with_batch_exporter(exporter)
                    .with_resource(
                        opentelemetry_sdk::Resource::builder()
                            .with_service_name("lorx-server")
                            .build(),
                    )
                    .build();
                let layer =
                    tracing_opentelemetry::layer().with_tracer(provider.tracer("lorx-server"));
                (Some(layer), Some(provider))
            }
            None => (None, None),
        };
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt)
            .with(otel)
            .try_init()?;
        Ok(Guard { provider })
    }
    #[cfg(not(feature = "otel"))]
    {
        if config.otlp_endpoint.is_some() {
            eprintln!(
                "lorx: otlp_endpoint is set but this build has no `otel` feature; traces are not exported"
            );
        }
        tracing_subscriber::registry()
            .with(filter)
            .with(fmt)
            .try_init()?;
        Ok(Guard {})
    }
}

use tracing_subscriber::Layer as _;
