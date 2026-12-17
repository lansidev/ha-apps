FROM rust:1-alpine AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM scratch
COPY --from=build /src/target/release/listyeet /listyeet
CMD ["/listyeet"]
