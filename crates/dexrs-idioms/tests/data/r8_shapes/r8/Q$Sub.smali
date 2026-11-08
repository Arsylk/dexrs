.class public Lr8/Q$Sub;
.super Lr8/Q$In;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Q;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Sub"
.end annotation

.method public constructor <init>(Lr8/Q;)V
    .registers 4
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    const-string v1, "a"
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    invoke-direct {p0, p1}, Lr8/Q$In;-><init>(Lr8/Q;)V
    return-void
.end method
