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
    .registers 4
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

    check-cast p0, Lfx/java/java17/Expr$Const;

    .line 23
    invoke-virtual {p0}, Lfx/java/java17/Expr$Const;->value()I

    move-result p0

    return p0

    .line 25
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Expr$Neg;

    if-eqz v0, :cond_1

    check-cast p0, Lfx/java/java17/Expr$Neg;

    .line 26
    invoke-virtual {p0}, Lfx/java/java17/Expr$Neg;->operand()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result p0

    neg-int p0, p0

    return p0

    .line 28
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Expr$Add;

    if-eqz v0, :cond_2

    check-cast p0, Lfx/java/java17/Expr$Add;

    .line 29
    invoke-virtual {p0}, Lfx/java/java17/Expr$Add;->left()Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v0

    invoke-virtual {p0}, Lfx/java/java17/Expr$Add;->right()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result p0

    add-int/2addr v0, p0

    return v0

    .line 31
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Expr$Mul;

    if-eqz v0, :cond_3

    check-cast p0, Lfx/java/java17/Expr$Mul;

    .line 32
    invoke-virtual {p0}, Lfx/java/java17/Expr$Mul;->left()Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result v0

    invoke-virtual {p0}, Lfx/java/java17/Expr$Mul;->right()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result p0

    mul-int/2addr v0, p0

    return v0

    .line 34
    :cond_3
    new-instance v0, Ljava/lang/IllegalArgumentException;

    invoke-static {p0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p0

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "unknown expression "

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    invoke-direct {v0, p0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method public static evalSample(III)I
    .registers 3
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

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->eval(Lfx/java/java17/Expr;)I

    move-result p0

    return p0
.end method

.method public static sample(III)Lfx/java/java17/Expr;
    .registers 7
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

    new-instance p0, Lfx/java/java17/Expr$Mul;

    new-instance v2, Lfx/java/java17/Expr$Const;

    invoke-direct {v2, p1}, Lfx/java/java17/Expr$Const;-><init>(I)V

    new-instance p1, Lfx/java/java17/Expr$Neg;

    new-instance v3, Lfx/java/java17/Expr$Const;

    invoke-direct {v3, p2}, Lfx/java/java17/Expr$Const;-><init>(I)V

    invoke-direct {p1, v3}, Lfx/java/java17/Expr$Neg;-><init>(Lfx/java/java17/Expr;)V

    invoke-direct {p0, v2, p1}, Lfx/java/java17/Expr$Mul;-><init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V

    invoke-direct {v0, v1, p0}, Lfx/java/java17/Expr$Add;-><init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V

    return-object v0
.end method

.method public static show(Lfx/java/java17/Expr;)Ljava/lang/String;
    .registers 4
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

    check-cast p0, Lfx/java/java17/Expr$Const;

    .line 39
    invoke-virtual {p0}, Lfx/java/java17/Expr$Const;->value()I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 40
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Expr$Neg;

    if-eqz v0, :cond_1

    check-cast p0, Lfx/java/java17/Expr$Neg;

    .line 41
    invoke-virtual {p0}, Lfx/java/java17/Expr$Neg;->operand()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "-"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 42
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Expr$Add;

    if-eqz v0, :cond_2

    check-cast p0, Lfx/java/java17/Expr$Add;

    .line 43
    invoke-virtual {p0}, Lfx/java/java17/Expr$Add;->left()Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0}, Lfx/java/java17/Expr$Add;->right()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object p0

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "("

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, " + "

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, ")"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 44
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Expr$Mul;

    if-eqz v0, :cond_3

    check-cast p0, Lfx/java/java17/Expr$Mul;

    .line 45
    invoke-virtual {p0}, Lfx/java/java17/Expr$Mul;->left()Lfx/java/java17/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0}, Lfx/java/java17/Expr$Mul;->right()Lfx/java/java17/Expr;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Expr;->show(Lfx/java/java17/Expr;)Ljava/lang/String;

    move-result-object p0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, " * "

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 47
    :cond_3
    const-string p0, "?"

    return-object p0
.end method

.method public static showSample(III)Ljava/lang/String;
    .registers 4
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

    move-result p0

    new-instance p1, Ljava/lang/StringBuilder;

    invoke-direct {p1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p2, " = "

    invoke-virtual {p1, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
