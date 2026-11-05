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

    iget-object v0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    iget-object p1, p1, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    invoke-static {v0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p1

    if-eqz p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget-object v0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    filled-new-array {v0}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(Lfx/java/java17/Expr;)V
    .registers 2
    .param p1, "operand"    # Lfx/java/java17/Expr;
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
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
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

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 12
    iget-object v0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    invoke-static {v0}, Lfx/java/java17/Expr$Neg$0;->m(Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public operand()Lfx/java/java17/Expr;
    .registers 2

    .line 12
    iget-object v0, p0, Lfx/java/java17/Expr$Neg;->operand:Lfx/java/java17/Expr;

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 12
    invoke-direct {p0}, Lfx/java/java17/Expr$Neg;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Expr$Neg;

    const-string v2, "operand"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
