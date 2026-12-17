FROM mcr.microsoft.com/dotnet/sdk:10.0
RUN dotnet tool install --tool-path /opt/ilspy ilspycmd --version 11.3.0.10298
# runs as the host user (compose.yaml), so no writable /root
ENV HOME=/tmp DOTNET_CLI_TELEMETRY_OPTOUT=1
ENTRYPOINT ["sh", "-c", "find /out -mindepth 1 -delete && /opt/ilspy/ilspycmd -p -r /in -o /out /in/Assembly-CSharp.dll"]
