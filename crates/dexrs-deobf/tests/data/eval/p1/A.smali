# Dispatch fixture (JVMS 5.4.5): a package-private method that classes of another package
# cannot override.
.class public Lt/p1/A;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method f()Ljava/lang/String;
    .registers 2
    const-string v0, "A"
    return-object v0
.end method
