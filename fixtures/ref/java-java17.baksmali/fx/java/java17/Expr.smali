.class public interface abstract Lfx/java/java17/Expr;
.super Ljava/lang/Object;
.source "Expr.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/Expr$Const;,
        Lfx/java/java17/Expr$Neg;,
        Lfx/java/java17/Expr$Add;,
        Lfx/java/java17/Expr$Mul;
    }
.end annotation


# direct methods
.method public static eval(Lfx/java/java17/Expr;)I
    .registers 5
    .param p0, "e"    # Lfx/java/java17/Expr;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "e"
        }
    .end annotation

    .line 22
    instance-of v0, p0, Lfx/java/java17/Expr$Const;

    if-eqz v0, :cond_0

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Const;

    .line 23
    .local v0, "c":Lfx/java/java17/Expr$Const;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Const;->value()I

    move-result v1

    return v1

    .line 25
    .end local v0    # "c":Lfx/java/java17/Expr$Const;
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Expr$Neg;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Neg;

    .line 26
    .local v0, "n":Lfx/java/java17/Expr$Neg;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Neg;->operand()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v1

    neg-int v1, v1

    return v1

    .line 28
    .end local v0    # "n":Lfx/java/java17/Expr$Neg;
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Expr$Add;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Add;

    .line 29
    .local v0, "a":Lfx/java/java17/Expr$Add;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Add;->left()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v1

    invoke-virtual {v0}, Lfx/java/java17/Expr$Add;->right()Lfx/java/java17/Expr;

    move-result-object v2

    invoke-static {v2}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v2

    add-int/2addr v1, v2

    return v1

    .line 31
    .end local v0    # "a":Lfx/java/java17/Expr$Add;
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Expr$Mul;

    if-eqz v0, :cond_3

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Mul;

    .line 32
    .local v0, "m":Lfx/java/java17/Expr$Mul;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Mul;->left()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v1

    invoke-virtual {v0}, Lfx/java/java17/Expr$Mul;->right()Lfx/java/java17/Expr;

    move-result-object v2

    invoke-static {v2}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v2

    mul-int/2addr v1, v2

    return v1

    .line 34
    .end local v0    # "m":Lfx/java/java17/Expr$Mul;
    :cond_3
    new-instance v0, Ljava/lang/IllegalArgumentException;

    invoke-static {p0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "unknown expression "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method public static evalSample(III)I
    .registers 4
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    .line 57
    invoke-static {p0, p1, p2}, Lfx/java/java17/Expr;->sample(III)Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v0

    return v0
.end method

.method public static sample(III)Lfx/java/java17/Expr;
    .registers 9
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    .line 53
    new-instance v0, Lfx/java/java17/Expr$Add;

    new-instance v1, Lfx/java/java17/Expr$Const;

    invoke-direct {v1, p0}, Lfx/java/java17/Expr$Const;-><init>(I)V

    new-instance v2, Lfx/java/java17/Expr$Mul;

    new-instance v3, Lfx/java/java17/Expr$Const;

    invoke-direct {v3, p1}, Lfx/java/java17/Expr$Const;-><init>(I)V

    new-instance v4, Lfx/java/java17/Expr$Neg;

    new-instance v5, Lfx/java/java17/Expr$Const;

    invoke-direct {v5, p2}, Lfx/java/java17/Expr$Const;-><init>(I)V

    invoke-direct {v4, v5}, Lfx/java/java17/Expr$Neg;-><init>(Lfx/java/java17/Expr;)V

    invoke-direct {v2, v3, v4}, Lfx/java/java17/Expr$Mul;-><init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V

    invoke-direct {v0, v1, v2}, Lfx/java/java17/Expr$Add;-><init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V

    return-object v0
.end method

.method public static show(Lfx/java/java17/Expr;)Ljava/lang/String;
    .registers 6
    .param p0, "e"    # Lfx/java/java17/Expr;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "e"
        }
    .end annotation

    .line 38
    instance-of v0, p0, Lfx/java/java17/Expr$Const;

    if-eqz v0, :cond_0

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Const;

    .line 39
    .local v0, "c":Lfx/java/java17/Expr$Const;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Const;->value()I

    move-result v1

    invoke-static {v1}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 40
    .end local v0    # "c":Lfx/java/java17/Expr$Const;
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Expr$Neg;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Neg;

    .line 41
    .local v0, "n":Lfx/java/java17/Expr$Neg;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Neg;->operand()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "-"

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 42
    .end local v0    # "n":Lfx/java/java17/Expr$Neg;
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Expr$Add;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Add;

    .line 43
    .local v0, "a":Lfx/java/java17/Expr$Add;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Add;->left()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v0}, Lfx/java/java17/Expr$Add;->right()Lfx/java/java17/Expr;

    move-result-object v2

    invoke-static {v2}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    const-string v4, "("

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v3, " + "

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v2, ")"

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 44
    .end local v0    # "a":Lfx/java/java17/Expr$Add;
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Expr$Mul;

    if-eqz v0, :cond_3

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Expr$Mul;

    .line 45
    .local v0, "m":Lfx/java/java17/Expr$Mul;
    invoke-virtual {v0}, Lfx/java/java17/Expr$Mul;->left()Lfx/java/java17/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v0}, Lfx/java/java17/Expr$Mul;->right()Lfx/java/java17/Expr;

    move-result-object v2

    invoke-static {v2}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v3, " * "

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 47
    .end local v0    # "m":Lfx/java/java17/Expr$Mul;
    :cond_3
    const-string v0, "?"

    return-object v0
.end method

.method public static showSample(III)Ljava/lang/String;
    .registers 6
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    .line 61
    invoke-static {p0, p1, p2}, Lfx/java/java17/Expr;->sample(III)Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v0

    invoke-static {p0, p1, p2}, Lfx/java/java17/Expr;->evalSample(III)I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, " = "

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
