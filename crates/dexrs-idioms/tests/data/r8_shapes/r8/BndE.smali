.class public final synthetic Lr8/BndE;
.super Ljava/lang/Object;

.implements Ljava/util/function/Function;

.field public final synthetic f$0:Ljava/lang/String;

.method public synthetic constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/BndE;->f$0:Ljava/lang/String;
    return-void
.end method

.method public final apply(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    iget-object v0, p0, Lr8/BndE;->f$0:Ljava/lang/String;
    check-cast p1, Ljava/lang/String;
    invoke-virtual {v0, p1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
