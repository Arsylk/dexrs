.class public Lov/X;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Two methods of one name and parameters (R8 output has them): the plan renames one.
.method public a(Ljava/lang/String;)I
    .registers 3
    const/4 v0, 0x1
    return v0
.end method

.method public a(Ljava/lang/String;)V
    .registers 2
    return-void
.end method

.method public a(Ljava/lang/Integer;)V
    .registers 2
    return-void
.end method
