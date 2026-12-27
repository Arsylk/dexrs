# kotlinc: a function returning Unit is void, and its bridge returns a value.
.class public final Lt/Hv;
.super Ljava/lang/Object;
.implements Lt/Hg;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;Lt/Hg<Ljava/lang/String;Ljava/lang/String;>;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final invoke(Ljava/lang/String;)V
    .registers 3
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    invoke-virtual {v0, p1}, Ljava/io/PrintStream;->print(Ljava/lang/String;)V
    return-void
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p0, p1}, Lt/Hv;->invoke(Ljava/lang/String;)V
    const-string p1, "."
    return-object p1
.end method
