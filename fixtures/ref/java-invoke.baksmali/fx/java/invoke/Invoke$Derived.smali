.class public Lfx/java/invoke/Invoke$Derived;
.super Lfx/java/invoke/Invoke$Base;
.source "Invoke.java"

# interfaces
.implements Lfx/java/invoke/Invoke$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/invoke/Invoke;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Derived"
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 54
    invoke-direct {p0}, Lfx/java/invoke/Invoke$Base;-><init>()V

    .line 55
    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    .param p1, "v"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 58
    invoke-direct {p0, p1}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    .line 59
    return-void
.end method

.method public constructor <init>(IJLjava/lang/Object;DILjava/lang/String;)V
    .registers 9
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # Ljava/lang/Object;
    .param p5, "d"    # D
    .param p7, "e"    # I
    .param p8, "f"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    .line 62
    invoke-direct/range {p0 .. p8}, Lfx/java/invoke/Invoke$Base;-><init>(IJLjava/lang/Object;DILjava/lang/String;)V

    .line 63
    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 77
    iget v0, p0, Lfx/java/invoke/Invoke$Derived;->v:I

    int-to-double v0, v0

    const-wide/high16 v2, 0x3ff8000000000000L    # 1.5

    mul-double/2addr v0, v2

    return-wide v0
.end method

.method public combine(IJLjava/lang/Object;DILjava/lang/String;)I
    .registers 10
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # Ljava/lang/Object;
    .param p5, "d"    # D
    .param p7, "e"    # I
    .param p8, "f"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    .line 87
    invoke-virtual/range {p0 .. p8}, Lfx/java/invoke/Invoke$Derived;->many(IJLjava/lang/Object;DILjava/lang/String;)I

    move-result v0

    return v0
.end method

.method public get()I
    .registers 2

    .line 67
    invoke-super {p0}, Lfx/java/invoke/Invoke$Base;->get()I

    move-result v0

    add-int/lit8 v0, v0, 0x1

    return v0
.end method

.method public many(IJLjava/lang/Object;DILjava/lang/String;)I
    .registers 10
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # Ljava/lang/Object;
    .param p5, "d"    # D
    .param p7, "e"    # I
    .param p8, "f"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    .line 72
    invoke-super/range {p0 .. p8}, Lfx/java/invoke/Invoke$Base;->many(IJLjava/lang/Object;DILjava/lang/String;)I

    move-result v0

    add-int/lit8 v0, v0, 0x1

    return v0
.end method

.method public name()Ljava/lang/String;
    .registers 3

    .line 82
    invoke-super {p0}, Lfx/java/invoke/Invoke$Shape;->name()Ljava/lang/String;

    move-result-object v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "!"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public toString()Ljava/lang/String;
    .registers 4

    .line 92
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object v0

    iget v1, p0, Lfx/java/invoke/Invoke$Derived;->v:I

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
