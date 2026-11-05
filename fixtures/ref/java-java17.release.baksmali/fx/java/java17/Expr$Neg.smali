.class public final Lfx/java/java17/Expr$Neg;
.super Lcom/android/tools/r8/RecordTag;
.source "Expr.java"

# interfaces
.implements Lfx/java/java17/Expr;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Neg"
.end annotation


# instance fields
.field private final operand:Lfx/java/java17/Expr;


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 3

    instance-of v0, p1, Lfx/java/java17/Expr$Neg;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Expr$Neg;

    iget-object p0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    iget-object p1, p1, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    invoke-static {p0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 1

    iget-object p0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    filled-new-array {p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public constructor <init>(Lfx/java/java17/Expr;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "operand"
        }
    .end annotation

    .line 12
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput-object p1, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 12
    invoke-direct {p0, p1}, Lfx/java/java17/Expr$Neg;->$record$equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 12
    iget-object p0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    invoke-static {p0}, Lfx/java/java17/Expr$Add$0;->m(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public operand()Lfx/java/java17/Expr;
    .registers 1

    .line 12
    iget-object p0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 12
    invoke-direct {p0}, Lfx/java/java17/Expr$Neg;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/java17/Expr$Neg;

    const-string v1, "operand"

    invoke-static {p0, v0, v1}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
