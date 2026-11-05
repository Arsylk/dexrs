.class public final Lfx/java/java17/Shapes$Circle;
.super Lcom/android/tools/r8/RecordTag;
.source "Shapes.java"

# interfaces
.implements Lfx/java/java17/Shapes$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Circle"
.end annotation


# instance fields
.field private final r:D


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 6

    instance-of v0, p1, Lfx/java/java17/Shapes$Circle;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Shapes$Circle;

    iget-wide v0, p0, Lfx/java/java17/Shapes$Circle;->r:D

    iget-wide v2, p1, Lfx/java/java17/Shapes$Circle;->r:D

    cmpl-double p1, v0, v2

    if-nez p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget-wide v0, p0, Lfx/java/java17/Shapes$Circle;->r:D

    invoke-static {v0, v1}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v0

    filled-new-array {v0}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(D)V
    .registers 3
    .param p1, "r"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 23
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput-wide p1, p0, Lfx/java/java17/Shapes$Circle;->r:D

    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 26
    const-wide/high16 v0, 0x4008000000000000L    # 3.0

    iget-wide v2, p0, Lfx/java/java17/Shapes$Circle;->r:D

    mul-double/2addr v2, v0

    iget-wide v0, p0, Lfx/java/java17/Shapes$Circle;->r:D

    mul-double/2addr v2, v0

    return-wide v2
.end method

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

    .line 23
    invoke-direct {p0, p1}, Lfx/java/java17/Shapes$Circle;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 23
    iget-wide v0, p0, Lfx/java/java17/Shapes$Circle;->r:D

    invoke-static {v0, v1}, Lfx/java/java17/Shapes$Circle$0;->m(D)I

    move-result v0

    return v0
.end method

.method public label()Ljava/lang/String;
    .registers 2

    .line 31
    const-string v0, "circle"

    return-object v0
.end method

.method public r()D
    .registers 3

    .line 23
    iget-wide v0, p0, Lfx/java/java17/Shapes$Circle;->r:D

    return-wide v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 23
    invoke-direct {p0}, Lfx/java/java17/Shapes$Circle;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Shapes$Circle;

    const-string v2, "r"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
