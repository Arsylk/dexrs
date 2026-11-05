.class public final Lfx/java/java17/TextBlocks;
.super Ljava/lang/Object;
.source "TextBlocks.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 10
    return-void
.end method

.method public static escapes()Ljava/lang/String;
    .registers 1

    .line 24
    const-string v0, "tab:\there\nkept trailing:  \njoined line\n\"quoted\" and \"\"\"triple\"\"\" and \\ back\nunicode: \u00e9 \u00e9 \u2211 \ud83d\ude00\n"

    return-object v0
.end method

.method public static json(Ljava/lang/String;I)Ljava/lang/String;
    .registers 4
    .param p0, "name"    # Ljava/lang/String;
    .param p1, "age"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "name",
            "age"
        }
    .end annotation

    .line 36
    const-string v0, "{\n  \"name\": \"%s\",\n  \"age\": %d\n}"

    .line 41
    .local v0, "template":Ljava/lang/String;
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    filled-new-array {p0, v1}, [Ljava/lang/Object;

    move-result-object v1

    invoke-static {v0, v1}, Ljava/lang/String;->format(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static lineCount(I)I
    .registers 4
    .param p0, "extra"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "extra"
        }
    .end annotation

    .line 54
    invoke-static {}, Lfx/java/java17/TextBlocks;->poem()Ljava/lang/String;

    move-result-object v0

    const-string v1, "\n"

    invoke-virtual {v0, v1}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;

    move-result-object v0

    array-length v0, v0

    invoke-static {}, Lfx/java/java17/TextBlocks;->escapes()Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;

    move-result-object v1

    array-length v1, v1

    add-int/2addr v0, v1

    add-int/2addr v0, p0

    return v0
.end method

.method public static poem()Ljava/lang/String;
    .registers 1

    .line 14
    const-string v0, "Roses are red,\n  violets are blue,\ntext blocks are strings\nand so are you.\n"

    return-object v0
.end method

.method public static sameAsLiteral()Z
    .registers 2

    .line 59
    const-string v0, "a\nb"

    .line 62
    .local v0, "block":Ljava/lang/String;
    const-string v1, "a\nb"

    if-ne v0, v1, :cond_0

    invoke-virtual {v0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    const/4 v1, 0x1

    goto :goto_0

    :cond_0
    const/4 v1, 0x0

    :goto_0
    return v1
.end method

.method public static sql(Ljava/lang/String;I)Ljava/lang/String;
    .registers 4
    .param p0, "table"    # Ljava/lang/String;
    .param p1, "limit"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "table",
            "limit"
        }
    .end annotation

    .line 46
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "SELECT *\nFROM "

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "\nLIMIT "

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
