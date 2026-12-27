.class final Ln/Cap$1;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;
.implements Ljava/lang/Cloneable;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Ln/Cap;->make(Ljava/lang/String;)Ljava/lang/Object;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.field final synthetic val$s:Ljava/lang/String;

.method constructor <init>(Ljava/lang/String;)V
    .registers 2
    iput-object p1, p0, Ln/Cap$1;->val$s:Ljava/lang/String;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method static show(ILjava/lang/Object;)V
    .registers 3
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(I)V
    invoke-virtual {v0, p1}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V
    return-void
.end method

.method public run()V
    .registers 3
    iget-object v0, p0, Ln/Cap$1;->val$s:Ljava/lang/String;
    new-instance v1, Ln/CapL;
    invoke-direct {v1}, Ln/CapL;-><init>()V
    invoke-interface {v1, v0}, Ljava/util/function/Consumer;->accept(Ljava/lang/Object;)V
    return-void
.end method
