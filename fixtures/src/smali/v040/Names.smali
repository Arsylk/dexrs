# DEX version 040, which smali writes from API 30, and the characters it added to
# SimpleName: the space U+0020, the no-break space U+00A0, the spaces U+2000 to U+200A
# and the narrow no-break space U+202F. Each is in a field or method name, between
# letters, and the code reads, writes and calls those members so that the names appear
# as operands too. Two names are spaces at their ends: a single space and " x ".
.class public Lfx/smali/v040/Names;
.super Ljava/lang/Object;
.source "Names.smali"

# U+0020
.field public static `a b`:I

# U+00A0
.field public static `a b`:J

# U+2000
.field public `a b`:Ljava/lang/String;

# U+202F
.field public `a b`:Z

# a single space
.field public static ` `:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "en quad"
    iput-object v0, p0, Lfx/smali/v040/Names;->`a b`:Ljava/lang/String;
    const/4 v0, 0x1
    iput-boolean v0, p0, Lfx/smali/v040/Names;->`a b`:Z
    return-void
.end method

# U+2001, em quad
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2002, en space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2003, em space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2004, three-per-em space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2005, four-per-em space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2006, six-per-em space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2007, figure space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2008, punctuation space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+2009, thin space
.method public static `m n`(I)I
    .registers 2
    sget v0, Lfx/smali/v040/Names;->`a b`:I
    add-int/2addr v0, p0
    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I
    move-result v0
    return v0
.end method

# U+200A, hair space
.method public static `m n`(I)I
    .registers 3
    sget-wide v0, Lfx/smali/v040/Names;->`a b`:J
    long-to-int v0, v0
    sput p0, Lfx/smali/v040/Names;->` `:I
    add-int/2addr v0, p0
    return v0
.end method

.method public ` x `()Ljava/lang/String;
    .registers 3
    iget-object v0, p0, Lfx/smali/v040/Names;->`a b`:Ljava/lang/String;
    iget-boolean v1, p0, Lfx/smali/v040/Names;->`a b`:Z
    if-eqz v1, :done
    const/4 v1, 0x2
    invoke-static {v1}, Lfx/smali/v040/Names;->`m n`(I)I
    :done
    return-object v0
.end method
